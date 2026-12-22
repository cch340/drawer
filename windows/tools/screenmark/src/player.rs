//! Plays the recording in the editor as it will be exported, with its sound, which sets the pace.

use crate::clock::{self, SECOND};
use crate::compose::Scene;
use crate::events::RecEvent;
use crate::mixer::{Frame, RATE};
use crate::reader::{Frames, Sounds};
use crate::sound::{default_device, stereo_float};
use drawer_shell::Proxy;
use image::RgbaImage;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoInitializeEx};
use winit::window::WindowId;

/// The preview is drawn at most this big.
pub const PREVIEW: (u32, u32) = (1280, 960);

enum Command {
    Play,
    Pause,
    Seek(i64),
    /// How it looks now, and the part that's kept.
    Look(Box<Scene>, i64, i64),
}

#[derive(Default)]
struct Shown {
    picture: Mutex<Option<RgbaImage>>,
    /// In 100 ns.
    position: AtomicI64,
    playing: AtomicBool,
}

pub struct Player {
    commands: Option<mpsc::Sender<Command>>,
    shown: Arc<Shown>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    /// Asks `window` for a frame whenever there's a new picture.
    pub fn open(path: PathBuf, proxy: Proxy<RecEvent>, window: WindowId) -> Player {
        let (commands, inbox) = mpsc::channel();
        let shown = Arc::new(Shown::default());
        let to = shown.clone();
        let thread = std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let tell = move || {
                let _ = proxy.send_event(RecEvent::Repaint(window));
            };
            if let Err(e) = run(&path, &inbox, &to, &tell) {
                eprintln!("preview: {e}");
            }
        });
        Player { commands: Some(commands), shown, thread: Some(thread) }
    }

    fn send(&self, command: Command) {
        if let Some(c) = &self.commands {
            let _ = c.send(command);
        }
    }

    pub fn play(&self) {
        self.shown.playing.store(true, Ordering::Relaxed);
        self.send(Command::Play);
    }

    pub fn pause(&self) {
        self.shown.playing.store(false, Ordering::Relaxed);
        self.send(Command::Pause);
    }

    pub fn seek(&self, at: i64) {
        self.shown.position.store(at, Ordering::Relaxed);
        self.send(Command::Seek(at));
    }

    pub fn set_look(&self, scene: Scene, start: i64, end: i64) {
        self.send(Command::Look(Box::new(scene), start, end));
    }

    pub fn is_playing(&self) -> bool {
        self.shown.playing.load(Ordering::Relaxed)
    }

    pub fn position(&self) -> i64 {
        self.shown.position.load(Ordering::Relaxed)
    }

    /// The picture, if there's a new one.
    pub fn take_picture(&self) -> Option<RgbaImage> {
        self.shown.picture.lock().ok()?.take()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.commands = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The sound device, playing the recording from one place on.
struct Speaker {
    client: IAudioClient,
    out: IAudioRenderClient,
    clock: IAudioClock,
    size: u32,
    sounds: Sounds,
    waiting: VecDeque<Frame>,
}

impl Speaker {
    fn start(path: &Path, at: i64) -> Option<Speaker> {
        let mut sounds = Sounds::open(path)?;
        sounds.seek(at).ok()?;
        unsafe {
            let (device, _) = default_device(eRender).ok()?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).ok()?;
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, SECOND / 5, 0, &stereo_float(), None).ok()?;
            let mut s = Speaker { out: client.GetService().ok()?, clock: client.GetService().ok()?, size: client.GetBufferSize().ok()?, sounds, waiting: VecDeque::new(), client };
            s.fill().ok()?;
            s.client.Start().ok()?;
            Some(s)
        }
    }

    fn fill(&mut self) -> windows::core::Result<()> {
        unsafe {
            let count = (self.size - self.client.GetCurrentPadding()?) as usize;
            while self.waiting.len() < count {
                match self.sounds.read()? {
                    Some(more) => self.waiting.extend(more),
                    None => self.waiting.extend(std::iter::repeat_n([0.0; 2], RATE as usize / 5)),
                }
            }
            if count > 0 {
                let to = std::slice::from_raw_parts_mut(self.out.GetBuffer(count as u32)? as *mut Frame, count);
                for (to, from) in to.iter_mut().zip(self.waiting.drain(..count)) {
                    *to = from;
                }
                self.out.ReleaseBuffer(count as u32, 0)?;
            }
        }
        Ok(())
    }

    /// How much has been heard, in 100 ns.
    fn heard(&self) -> windows::core::Result<i64> {
        unsafe {
            let mut position = 0u64;
            self.clock.GetPosition(&mut position, None)?;
            Ok((position as f64 / self.clock.GetFrequency()?.max(1) as f64 * SECOND as f64) as i64)
        }
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

fn run(path: &Path, inbox: &mpsc::Receiver<Command>, shown: &Shown, tell: &dyn Fn()) -> windows::core::Result<()> {
    let mut frames = Frames::open(path, PREVIEW)?;
    let (mut scene, mut start, mut end): (Option<Box<Scene>>, i64, i64) = (None, 0, frames.length);
    let mut at = 0i64;
    let mut raw = frames.at(0)?;
    // While playing: where from, since when, and the sound.
    let mut playing: Option<(i64, i64, Option<Speaker>)> = None;
    let mut redraw = true;
    let mut jump = false;
    loop {
        // Everything that's waiting: dragging along the timeline sends many, and only the last counts.
        let first = if playing.is_some() || redraw { inbox.try_recv() } else { inbox.recv().map_err(|_| mpsc::TryRecvError::Disconnected) };
        let mut next = first;
        loop {
            match next {
                Ok(Command::Play) => {
                    if at < start || at >= end - SECOND / 30 {
                        at = start;
                        raw = frames.at(at)?.or(raw);
                    }
                    playing = Some((at, clock::now(), Speaker::start(path, at)));
                }
                Ok(Command::Pause) => playing = None,
                Ok(Command::Seek(to)) => {
                    at = to.clamp(0, frames.length);
                    (jump, redraw) = (true, true);
                }
                Ok(Command::Look(s, from, to)) => {
                    (scene, start, end, redraw) = (Some(s), from, to, true);
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
            }
            next = inbox.try_recv();
        }
        if std::mem::take(&mut jump) {
            raw = frames.at(at)?.or(raw);
            if playing.is_some() {
                playing = Some((at, clock::now(), Speaker::start(path, at)));
            }
        }
        if let Some((from, since, speaker)) = &mut playing {
            let gone = match speaker {
                Some(s) => {
                    s.fill()?;
                    s.heard()?
                }
                None => clock::now() - *since,
            };
            at = *from + gone;
            if at >= end {
                at = start;
                playing = None;
                raw = frames.at(at)?.or(raw);
                redraw = true;
            } else if let Some(p) = frames.forward(at)? {
                raw = Some(p);
                redraw = true;
            }
        }
        if std::mem::take(&mut redraw)
            && let (Some(scene), Some(raw)) = (&scene, &raw)
        {
            let picture = scene.draw(raw, (at as f64 * 1000.0 / SECOND as f64) as f32);
            if let Ok(mut slot) = shown.picture.lock() {
                *slot = Some(picture);
            }
            shown.position.store(at, Ordering::Relaxed);
            shown.playing.store(playing.is_some(), Ordering::Relaxed);
            tell();
        }
        if playing.is_some() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
