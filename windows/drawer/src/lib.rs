//! Drawer for Windows: one tray app that runs Drawer's tools, Cropmark (screenshots and
//! markup) and Clipmark (clipboard history), with one tray icon, one Settings window and one
//! sign-in entry. See `windows/README.md`.

pub mod app;
pub mod debug;
pub mod events;
pub mod host;
pub mod icon;
pub mod install;
pub mod menu_icons;
pub mod migrate;
pub mod settings;
pub mod settings_window;
pub mod transfer;
pub mod transfer_ui;
pub mod tray;

/// Entry point for the binary.
pub fn run(args: Vec<String>) -> i32 {
    init_process();
    if args.iter().any(|a| a == "--version") {
        println!("Drawer {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    if args.iter().any(|a| a == install::SET_UP_FLAG) {
        return install::set_up(&args);
    }
    if args.iter().any(|a| a.starts_with("--debug-")) {
        return debug::run(&args);
    }
    app::run(&args)
}

/// Per-monitor DPI awareness (so every coordinate is a physical pixel), then a console for
/// harness output when there isn't one.
pub fn init_process() {
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    // Fails harmlessly if the manifest already set it.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    drawer_win::console::attach();
}
