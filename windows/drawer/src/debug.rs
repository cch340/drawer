//! The debug harness. `Drawer.exe --debug-…` runs one part of Drawer or of a tool, without the
//! tray, shortcuts, links or real settings:
//!
//! - `--debug-settings 0-4 [--grab-to file.png] [--show-in-captures] [--quit-after S]`: the
//!   Settings window on General, Capture, Clipboard, Shortcuts or About, over sample tools
//!   (default settings, a sample history in memory, a local "Open at login"). Prints
//!   `WINDOW x,y,w,h "Drawer Settings" … HWND n`; `--grab-to` saves an image of it.
//!   `--lose-gpu-after S` destroys the shared graphics device then, as a driver reset would.
//!   Prints `GPU generation N` as Settings' device changes: 0 means it shares the device the
//!   tools made, and a new number after a loss means it recovered.
//! - `--debug-popup`, `--debug-read`: Clipmark's (see `clipmark::debug`).
//! - Every other `--debug-…` flag is Cropmark's (see `cropmark::debug`).

use crate::app::Drawer;
use crate::events::DrawerEvent;
use crate::settings_window::Page;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use winit::event_loop::EventLoop;

pub fn run(args: &[String]) -> i32 {
    let Some(flag) = args.iter().find(|a| a.starts_with("--debug-")).cloned() else { return 2 };
    match flag.as_str() {
        "--debug-settings" => settings(args),
        "--debug-popup" | "--debug-read" => clipmark::run_debug(args),
        _ => cropmark::run_debug(args),
    }
}

fn value(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
}

fn settings(args: &[String]) -> i32 {
    let Some(page) = value(args, "--debug-settings").and_then(|s| s.parse::<usize>().ok()).and_then(|n| Page::ALL.get(n).copied()) else {
        eprintln!("--debug-settings needs a page number 0-4 (General, Capture, Clipboard, Shortcuts, About)");
        return 2;
    };
    drawer_win::exclude::set_show_in_captures(args.iter().any(|a| a == "--show-in-captures"));
    let quit_after = value(args, "--quit-after").and_then(|s| s.parse::<f32>().ok()).unwrap_or(5.0);
    let event_loop = match EventLoop::<DrawerEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let mut drawer = Drawer::new(event_loop.create_proxy(), false);
    let (area, _) = drawer_win::input::work_area_at(0, 0);
    drawer.open_at_start = Some((page, (area.left + 40, area.top + 40)));
    drawer.report_window = true;
    drawer.grab_to = value(args, "--grab-to").map(PathBuf::from);
    drawer.quit_at = Some(Instant::now() + Duration::from_secs_f32(quit_after));
    drawer.lose_gpu_at = value(args, "--lose-gpu-after").and_then(|s| s.parse::<f32>().ok()).map(|s| Instant::now() + Duration::from_secs_f32(s));
    match event_loop.run_app(&mut drawer) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
