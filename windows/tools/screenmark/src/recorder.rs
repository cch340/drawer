//! One recording, on a thread of its own.
//!
//! The clock sets the pace, not the screen: every tick of the video's frame rate gets a frame.
//! Windows only sends a picture when something changed, so a still screen would otherwise have
//! none. Which picture a tick gets goes by the time each was on the screen, not by when it got
//! here: a 59.95 Hz monitor recorded at 60 would otherwise lose and repeat frames in turns.

use crate::clock::{self, SECOND, Timeline};
use crate::encoder::{Encoder, SOUND, VideoFormat};
use crate::mixer::{Mixer, RATE};
use crate::mp4;
use crate::screen::{self, Converter, Gpu, Look, Screen};
use crate::sound::{self, Source};
use drawer_shell::PixelRect;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, GetCurrentThread, SetThreadPriority, SetWaitableTimer, THREAD_PRIORITY_HIGHEST, TIMER_ALL_ACCESS, WaitForMultipleObjects,
};
use windows::core::PCWSTR;

/// How long a tick waits for a picture that's still on its way.
const PICTURE_DELAY: i64 = SECOND / 50;
/// Behind by more frames than this, the recorder leaves some out.
const CATCH_UP: i64 = 10;
/// An encoder that takes nothing for this long won't any more.
const STUCK: i64 = 10 * SECOND;

/// Sound is mixed this long after it was heard, so that every source's has arrived.
const SOUND_DELAY: i64 = SECOND / 4;

#[derive(Clone, Debug)]
pub struct Options {
    /// In virtual-screen physical pixels. All of it is taken from the monitor its middle is on.
    pub area: PixelRect,
    pub fps: u32,
    pub cursor: bool,
    /// Windows' colored border around what's being recorded.
    pub border: bool,
    pub sources: Vec<Source>,
    /// Use the graphics card's encoder (the processor's if it has none).
    pub hardware: bool,
    pub path: PathBuf,
    /// For the harness: from the first, for the second, in seconds, no sound is passed on, as on a PC
    /// that's suddenly busy.
    pub hiccup: Option<(f32, f32)>,
    /// For the harness: from the first, for the second, in seconds since it started (pauses too), the
    /// encoder takes nothing.
    pub stall: Option<(f32, f32)>,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub size: (u32, u32),
    /// When it started ([`clock`]).
    pub start: i64,
    /// The recording's length, in 100 ns.
    pub length: i64,
    pub written: u64,
    /// How often the encoder was full, and frames missing because of that or the recorder itself.
    pub encoder_behind: u64,
    pub late: u64,
    /// Pictures Windows sent.
    pub pictures: u64,
    pub hardware: Option<String>,
    pub border_hidden: bool,
    pub hdr: bool,
    /// Per source, sound frames added or left out to keep in step.
    pub adjusted: Vec<i64>,
}

#[derive(Debug)]
enum Command {
    Pause(i64),
    Resume(i64),
    Stop(i64),
}

#[derive(Debug)]
pub struct Recording {
    /// When it started ([`clock`]).
    pub start: i64,
    /// The file it becomes.
    pub path: PathBuf,
    commands: mpsc::Sender<Command>,
    thread: JoinHandle<Result<Report, String>>,
}

/// Where the recording is kept until it's finished.
pub fn unfinished(path: &Path) -> PathBuf {
    path.with_extension("recording.mp4")
}

impl Recording {
    /// Starts, and returns once the first picture is there. Fails if recording isn't possible.
    pub fn start(options: Options) -> Result<Recording, String> {
        let (commands, inbox) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        let path = options.path.clone();
        let thread = std::thread::Builder::new()
            .name("screenmark recorder".into())
            .spawn(move || record(&options, &inbox, &ready))
            .map_err(|e| e.to_string())?;
        match started.recv() {
            Ok(start) => Ok(Recording { commands, thread, start, path }),
            Err(_) => Err(thread.join().map_or_else(|_| "the recorder stopped".into(), |r| r.err().unwrap_or_default())),
        }
    }

    pub fn pause(&self) {
        let _ = self.commands.send(Command::Pause(clock::now()));
    }

    pub fn resume(&self) {
        let _ = self.commands.send(Command::Resume(clock::now()));
    }

    /// Whether it ended by itself, because of an error: [`Recording::stop`] says which.
    pub fn is_over(&self) -> bool {
        self.thread.is_finished()
    }

    /// Ends the recording and finishes the file.
    pub fn stop(self) -> Result<Report, String> {
        let _ = self.commands.send(Command::Stop(clock::now()));
        self.thread.join().map_err(|_| "the recorder stopped".to_string())?
    }
}

struct Timer(HANDLE);

impl Timer {
    fn new() -> windows::core::Result<Timer> {
        unsafe { CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0).map(Timer) }
    }

    fn set(&self, after: i64) -> windows::core::Result<()> {
        // Below zero: from now.
        unsafe { SetWaitableTimer(self.0, &-after.max(1), 0, None, None, false) }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn record(options: &Options, inbox: &mpsc::Receiver<Command>, ready: &mpsc::Sender<i64>) -> Result<Report, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let (monitor, bounds) = screen::monitor_at(&options.area);
    let area = screen::fit(&options.area, &bounds).ok_or("The area is too small, or not on a screen.")?;
    let part = unfinished(&options.path);
    let stop_sound = Arc::new(AtomicBool::new(false));
    // The screen stays on, and the PC awake, until this thread ends.
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED) };
    // Little work, but it can't wait for whatever else the PC is busy with.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let result = run(options, inbox, ready, monitor, &bounds, &area, &part, &stop_sound);
    stop_sound.store(true, Ordering::Relaxed);
    let copied = mp4::copy(&part, &options.path, i64::MAX);
    let report = match (result, &copied) {
        (Ok(report), _) => report,
        (Err(e), Ok(_)) => {
            let _ = std::fs::remove_file(&part);
            return Err(format!("It stopped early ({}). What was recorded until then is in {}", e.message(), options.path.display()));
        }
        (Err(e), Err(_)) => return Err(format!("Recording failed: {}", e.message())),
    };
    match copied {
        // The recording is only let go once all of it is in the finished file.
        Ok(frames) if frames as u64 >= report.written => {
            let _ = std::fs::remove_file(&part);
            Ok(report)
        }
        other => {
            let _ = std::fs::remove_file(&options.path);
            let why = other.err().map_or("some of it is missing".to_string(), |e| e.to_string());
            Err(format!("Couldn't finish the file ({why}). The recording is in {}", part.display()))
        }
    }
}

/// Does what it's been told since the last time.
fn obey(inbox: &mpsc::Receiver<Command>, timeline: &mut Timeline, stopped: &mut Option<i64>) {
    loop {
        match inbox.try_recv() {
            Ok(Command::Pause(at)) => timeline.pause(at),
            Ok(Command::Resume(at)) => timeline.resume(at),
            Ok(Command::Stop(at)) => *stopped = stopped.or(Some(at)),
            Err(mpsc::TryRecvError::Empty) => return,
            // Nobody is left to say stop.
            Err(mpsc::TryRecvError::Disconnected) => {
                *stopped = stopped.or(Some(clock::now()));
                return;
            }
        }
    }
}

/// How long the video is by `at`.
fn length_at(timeline: &Timeline, stopped: Option<i64>, at: i64) -> i64 {
    timeline.length(stopped.map_or(at, |s| s.min(at)).max(timeline.start()))
}

/// Whether what was on the screen at `at` is no part of the video: during a pause, or after the end.
fn left_out(timeline: &Timeline, stopped: Option<i64>, at: i64) -> bool {
    timeline.is_paused_at(at) || stopped.is_some_and(|s| at > s)
}

#[allow(clippy::too_many_arguments)]
fn run(
    options: &Options,
    inbox: &mpsc::Receiver<Command>,
    ready: &mpsc::Sender<i64>,
    monitor: windows::Win32::Graphics::Gdi::HMONITOR,
    bounds: &PixelRect,
    area: &PixelRect,
    part: &Path,
    stop_sound: &Arc<AtomicBool>,
) -> windows::core::Result<Report> {
    let gpu = Gpu::for_monitor(monitor)?;
    let format = VideoFormat::screen(area.w, area.h, options.fps);
    let sound = (!options.sources.is_empty()).then_some(SOUND);
    let mut encoder = match Encoder::new(&gpu, part, format, sound, options.hardware) {
        Err(_) if options.hardware => Encoder::new(&gpu, part, format, sound, false)?,
        made => made?,
    };
    let (packets, heard) = mpsc::channel();
    let listeners: Vec<_> =
        options.sources.iter().enumerate().map(|(i, s)| sound::listen(*s, i, packets.clone(), stop_sound.clone())).collect();
    let mut mixer = Mixer::new(listeners.len());

    let mut screen = Screen::watch(&gpu, monitor, bounds, area, Look { cursor: options.cursor, border: options.border })?;
    let converter = Converter::new(&gpu, &screen.picture, (area.w, area.h), (area.w, area.h), options.fps)?;
    let timer = Timer::new()?;
    let wait = |until: i64, arrived: HANDLE| -> windows::core::Result<()> {
        let left = until - clock::now();
        if left > 0 {
            timer.set(left)?;
            unsafe { WaitForMultipleObjects(&[timer.0, arrived], false, 1000) };
        }
        Ok(())
    };
    // The first picture comes at once, even of a still screen.
    let give_up = clock::now() + 3 * SECOND;
    loop {
        if let Some((_, picture)) = screen.newest()? {
            screen.take(picture)?;
            break;
        }
        if clock::now() > give_up {
            return Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "Windows sent no picture of the screen"));
        }
        wait(give_up, screen.arrived.0)?;
    }

    let start = clock::now();
    let mut timeline = Timeline::new(start);
    let _ = ready.send(start);
    let mut report = Report {
        size: (area.w, area.h),
        start,
        hardware: encoder.hardware.clone(),
        border_hidden: screen.border_hidden,
        hdr: screen::is_hdr(monitor),
        ..Default::default()
    };
    let to_sound = |t: i64| t as f64 * RATE as f64 / SECOND as f64;
    let tick = |index: i64| index * SECOND / options.fps as i64;
    // A picture belongs to the tick it's nearest to, so a tick's last chance is half a frame on.
    let closes = |index: i64| tick(index) + tick(1) / 2;
    let mut next = 0i64;
    // Writes the ticks that closed by `length`, with the picture as it is.
    let write = |next: &mut i64, length: i64, encoder: &mut Encoder, report: &mut Report| -> windows::core::Result<()> {
        let behind = (length - closes(*next)) * options.fps as i64 / SECOND;
        if behind > CATCH_UP {
            report.late += behind as u64;
            *next += behind;
        }
        let since = (clock::now() - start) as f32 / SECOND as f32;
        let stalled = options.stall.is_some_and(|(at, long)| (0.0..long).contains(&(since - at)));
        while closes(*next) <= length {
            match !stalled && encoder.frame(*next, |texture, slice| converter.convert(texture, slice))? {
                true => report.written += 1,
                // It takes nothing now: later then. Sound, pausing and stopping can't wait for it,
                // and it may need the sound first.
                false => {
                    report.encoder_behind += 1;
                    return Ok(());
                }
            }
            *next += 1;
        }
        Ok(())
    };
    let mut stopped = None;
    // The frames the encoder had taken, and since when it's been that many.
    let mut taken = (0, start);
    // A picture that has to wait, and the length the video must reach before it's taken.
    let mut waiting = None;
    let end = loop {
        obey(inbox, &mut timeline, &mut stopped);
        let now = clock::now();
        // No more than are waiting now: more may come as fast as they're taken.
        for _ in 0..4 {
            let Some((at, picture)) = screen.newest()? else { break };
            // A pause or stop from before this picture has been sent by now.
            obey(inbox, &mut timeline, &mut stopped);
            let length = length_at(&timeline, stopped, at);
            write(&mut next, length, &mut encoder, &mut report)?;
            // What's on the screen during a pause, or after the end, must never be in the video:
            // not even in frames from before it that the encoder hasn't had room for yet.
            if left_out(&timeline, stopped, at) && closes(next) <= length {
                waiting = Some((length, picture));
            } else {
                waiting = None;
                screen.take(picture)?;
            }
        }
        if let Some((length, picture)) = waiting.take() {
            write(&mut next, length, &mut encoder, &mut report)?;
            if closes(next) <= length {
                waiting = Some((length, picture));
            } else {
                screen.take(picture)?;
            }
        }
        let length_at = |t: i64| length_at(&timeline, stopped, t);
        write(&mut next, length_at(now - PICTURE_DELAY), &mut encoder, &mut report)?;
        let length = length_at(now);
        for packet in heard.try_iter() {
            if let Some(at) = timeline.position(packet.at) {
                mixer.push(packet.track, to_sound(at), &packet.frames);
            }
        }
        let held_up = options.hiccup.is_some_and(|(at, long)| (0.0..long).contains(&(length as f32 / SECOND as f32 - at)));
        if report.written != taken.0 || timeline.is_paused() {
            taken = (report.written, now);
        } else if now - taken.1 > STUCK {
            return Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "the video encoder stopped"));
        }
        if sound.is_some() && (!held_up || stopped.is_some()) {
            let ready = timeline.length((now - SOUND_DELAY).max(start)).min(length);
            encoder.sound(&mixer.take(to_sound(ready) as u64))?;
        }
        let behind = closes(next) <= length_at(now - PICTURE_DELAY);
        if let Some(at) = stopped
            && !behind
            && now - at >= if sound.is_some() { SOUND_DELAY } else { PICTURE_DELAY }
        {
            break length;
        }
        let until = if behind { now + SECOND / 500 } else if timeline.is_paused() || stopped.is_some() { now + SECOND / 50 } else { now + (closes(next) + PICTURE_DELAY - length).max(0) };
        wait(until, screen.arrived.0)?;
    };
    report.pictures = screen.frames;
    drop(screen);
    stop_sound.store(true, Ordering::Relaxed);
    for listener in listeners {
        let _ = listener.join();
    }
    report.length = end;
    report.adjusted = mixer.adjusted();
    encoder.finish()?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_screen_shows_in_a_pause_or_after_the_end_is_left_out() {
        let (send, inbox) = mpsc::channel();
        let (mut timeline, mut stopped) = (Timeline::new(100), None);
        for command in [Command::Pause(200), Command::Resume(300), Command::Stop(400), Command::Stop(450)] {
            send.send(command).unwrap();
        }
        obey(&inbox, &mut timeline, &mut stopped);
        assert_eq!(stopped, Some(400), "the first stop counts");
        let out = |at| left_out(&timeline, stopped, at);
        assert_eq!([50, 150, 200, 299, 300, 400, 401].map(out), [false, false, true, true, false, false, true]);
        assert_eq!([50, 150, 250, 350, 900].map(|at| length_at(&timeline, stopped, at)), [0, 50, 100, 150, 200]);
    }

    #[test]
    fn it_stops_when_nobody_is_left_to_say_so() {
        let (send, inbox) = mpsc::channel::<Command>();
        drop(send);
        let mut stopped = None;
        obey(&inbox, &mut Timeline::new(0), &mut stopped);
        assert!(stopped.is_some());
    }
}
