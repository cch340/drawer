//! Clipmark for Windows: a clipboard history in the tray. It keeps what you copy (text,
//! images, files), and a shortcut opens a searchable list that pastes back into the app you
//! were using. Part of Drawer, next to Cropmark. See `windows/README.md`.

pub mod app;
pub mod capture;
pub mod debug;
pub mod events;
pub mod host;
pub mod model;
pub mod paste;
pub mod popup;
pub mod search;
pub mod settings;
pub mod store;
pub mod tray;

/// Entry point shared by the binary and the debug harness.
pub fn run(args: Vec<String>) -> i32 {
    init_process();
    if args.iter().any(|a| a == "--version") {
        println!("Clipmark {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    if args.iter().any(|a| a.starts_with("--debug-")) {
        return debug::run(&args);
    }
    app::run()
}

/// Per-monitor DPI awareness (so every coordinate is a physical pixel), then a console for
/// harness output when there isn't one.
pub fn init_process() {
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    drawer_win::console::attach();
}
