//! The capture loop of a scrolling capture: a worker thread grabs the area every 100 ms and
//! stitches the frames, reporting progress to the app. Port of `ScrollingCaptureSession.run`.

use super::stitcher::{Outcome, Stitcher};
use crate::PixelRect;
use crate::app::events::AppEvent;
use image::RgbaImage;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;
use winit::event_loop::EventLoopProxy;

pub struct ScrollSession {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<Stitcher>>,
}

impl ScrollSession {
    /// Starts capturing `area` (virtual-screen pixels).
    pub fn start(area: PixelRect, proxy: EventLoopProxy<AppEvent>) -> ScrollSession {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let worker = std::thread::spawn(move || run(area, proxy, flag));
        ScrollSession { stop, worker: Some(worker) }
    }

    /// Stops the loop and, if keeping, joins the frames into one tall image.
    pub fn finish(mut self, keep: bool) -> Option<RgbaImage> {
        self.stop.store(true, Ordering::SeqCst);
        let stitcher = self.worker.take()?.join().ok()?;
        if keep { stitcher.compose() } else { None }
    }
}

impl Drop for ScrollSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn run(area: PixelRect, proxy: EventLoopProxy<AppEvent>, stop: Arc<AtomicBool>) -> Stitcher {
    let mut stitcher = Stitcher::new();
    let mut last: Option<(Outcome, u32, Option<String>)> = None;
    while !stop.load(Ordering::SeqCst) {
        let (outcome, problem) = match crate::capture::screen::capture_rect(area) {
            Ok(frame) => (stitcher.add(&frame), None),
            Err(e) => (Outcome::Unchanged, Some(format!("Capture failed: {e}"))),
        };
        let height = stitcher.height();
        // Only tell the app when something changed.
        let state = (outcome, height, problem.clone());
        if last.as_ref() != Some(&state) {
            last = Some(state);
            let _ = proxy.send_event(AppEvent::ScrollUpdate { outcome, height, problem });
        }
        if outcome == Outcome::Full {
            let _ = proxy.send_event(AppEvent::ScrollFinish { keep: true });
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    stitcher
}
