//! Cropmark for Windows: a tray app that captures the screen, then lets you mark up,
//! measure and read what you captured. See `windows/README.md`.
#![allow(
    // The 4-byte pixel loops read clearly with chunks_exact; as_chunks needs a newer toolchain.
    clippy::chunks_exact_to_as_chunks
)]


pub mod annotations;
pub mod app;
pub mod capture;
pub mod debug;
pub mod debug_grab;
pub mod debug_windows;
pub mod editor;
pub mod overlay;
pub mod screenshot;
pub mod scrolling;
pub mod settings;
pub mod ui;

pub use screenshot::{PixelRect, Screenshot};

/// Entry point shared by the binary and the debug harness.
pub fn run(args: Vec<String>) -> i32 {
    init_process();
    if args.iter().any(|a| a == "--version") {
        println!("Cropmark {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    if args.iter().any(|a| a.starts_with("--debug-")) {
        return debug::run(&args);
    }
    app::run(&args)
}

/// Per-monitor DPI awareness (so every coordinate is a physical pixel), then a console
/// for harness output when there isn't one.
pub fn init_process() {
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    // Fails harmlessly if a manifest already set it.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    ui::console::attach();
}
