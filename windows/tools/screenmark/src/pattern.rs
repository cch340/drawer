//! What the harness records to check a recording against: a small window that flashes white at
//! the moment a very quiet tone is played, once a second, next to patches of known colors and a
//! strip that changes with every frame.

use crate::clock::{self, SECOND};
use crate::mixer::{Frame, RATE};
use crate::sound::{default_device, stereo_float};
use drawer_shell::PixelRect;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, GetDC, GdiFlush, ReleaseDC};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

pub const SIZE: (u32, u32) = (320, 180);
/// Hardly heard by a person, and not in much music either.
pub const TONE: f32 = 14_000.0;
const LOUDNESS: f32 = 0.02;
/// How long a flash and its tone last.
const FLASH: f64 = 0.1;
/// The patches, left to right along the top of the right half, and their colors.
pub const PATCHES: [[u8; 3]; 4] = [[230, 30, 30], [30, 200, 60], [40, 70, 230], [128, 128, 128]];

/// The middle of patch `i`, in the window.
pub fn patch(i: usize) -> (u32, u32) {
    (180 + 40 * i as u32, 60)
}
pub const FLASHING: (u32, u32) = (80, 60);
pub const STRIP_Y: u32 = 160;

pub struct Pattern {
    pub area: PixelRect,
    /// Whether there's a device to play the tone on.
    pub has_sound: bool,
    /// When the tone's second 0 was heard, by the sound device's own clock.
    heard_zero: Arc<AtomicI64>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Pattern {
    pub fn show(x: i32, y: i32) -> Result<Pattern, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (ready, shown) = mpsc::channel();
        let stopping = stop.clone();
        let heard_zero = Arc::new(AtomicI64::new(0));
        let zero = heard_zero.clone();
        let thread = std::thread::spawn(move || {
            if let Err(e) = run(x, y, &stopping, &ready, &zero) {
                eprintln!("test pattern: {e}");
            }
        });
        let has_sound = shown.recv().map_err(|_| "the test pattern didn't open".to_string())?;
        Ok(Pattern { area: PixelRect { x, y, w: SIZE.0, h: SIZE.1 }, has_sound, heard_zero, stop, thread: Some(thread) })
    }

    pub fn heard_zero(&self) -> i64 {
        self.heard_zero.load(Ordering::Relaxed)
    }
}

impl Drop for Pattern {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Tone {
    client: IAudioClient,
    out: IAudioRenderClient,
    clock: IAudioClock,
    size: u32,
    written: u64,
}

impl Tone {
    fn start() -> windows::core::Result<Tone> {
        unsafe {
            let (device, _) = default_device(eRender)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, SECOND / 5, 0, &stereo_float(), None)?;
            let mut tone = Tone { out: client.GetService()?, clock: client.GetService()?, size: client.GetBufferSize()?, written: 0, client };
            tone.fill()?;
            tone.client.Start()?;
            Ok(tone)
        }
    }

    fn fill(&mut self) -> windows::core::Result<()> {
        unsafe {
            let count = self.size - self.client.GetCurrentPadding()?;
            if count == 0 {
                return Ok(());
            }
            let data = std::slice::from_raw_parts_mut(self.out.GetBuffer(count)? as *mut Frame, count as usize);
            for (i, frame) in data.iter_mut().enumerate() {
                let n = self.written + i as u64;
                let on = n >= RATE as u64 && (n % RATE as u64) < (FLASH * RATE as f64) as u64;
                let turns = (n % RATE as u64) as f32 * TONE / RATE as f32;
                *frame = [if on { (turns.fract() * std::f32::consts::TAU).sin() * LOUDNESS } else { 0.0 }; 2];
            }
            self.out.ReleaseBuffer(count, 0)?;
            self.written += count as u64;
        }
        Ok(())
    }

    /// The second of the tone that's being heard now.
    fn heard(&self) -> windows::core::Result<f64> {
        unsafe {
            let (mut position, mut at) = (0u64, 0u64);
            self.clock.GetPosition(&mut position, Some(&mut at))?;
            Ok(position as f64 / self.clock.GetFrequency()? as f64 + (clock::now() - at as i64) as f64 / SECOND as f64)
        }
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(window, message, w, l) }
}

fn run(x: i32, y: i32, stop: &AtomicBool, ready: &mpsc::Sender<bool>, zero: &AtomicI64) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let class = w!("ScreenmarkTestPattern");
        let instance = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: instance, lpszClassName: class, ..Default::default() });
        let style = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let window = CreateWindowExW(style, class, w!("Screenmark test"), WS_POPUP, x, y, SIZE.0 as i32, SIZE.1 as i32, None, None, Some(instance), None)?;
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let dc = GetDC(Some(window));
        let fill = |x: i32, y: i32, w: i32, h: i32, [r, g, b]: [u8; 3]| {
            let brush = CreateSolidBrush(COLORREF(u32::from_le_bytes([r, g, b, 0])));
            FillRect(dc, &RECT { left: x, top: y, right: x + w, bottom: y + h }, brush);
            let _ = DeleteObject(brush.into());
        };
        let mut tone = Tone::start().ok();
        let started = clock::now();
        let mut frame = 0u32;
        while !stop.load(Ordering::Relaxed) {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            let second = match &mut tone {
                Some(t) => {
                    t.fill()?;
                    t.heard()?
                }
                None => (clock::now() - started) as f64 / SECOND as f64,
            };
            zero.store(clock::now() - (second * SECOND as f64) as i64, Ordering::Relaxed);
            let on = second >= 1.0 && second.fract() < FLASH;
            fill(0, 0, 160, 140, if on { [255; 3] } else { [0; 3] });
            for (i, color) in PATCHES.iter().enumerate() {
                fill(160 + 40 * i as i32, 0, 40, 140, *color);
            }
            // Ten squares: the frame's number in binary.
            for bit in 0..10 {
                fill(bit * 32, 140, 32, 40, if frame >> bit & 1 == 1 { [255; 3] } else { [0; 3] });
            }
            let _ = GdiFlush();
            if frame == 3 {
                let _ = ready.send(tone.is_some());
            }
            frame += 1;
            // Until this frame is on the screen.
            windows::Win32::Graphics::Dwm::DwmFlush()?;
        }
        ReleaseDC(Some(window), dc);
        DestroyWindow(window)?;
    }
    Ok(())
}
