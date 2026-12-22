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
pub mod reread;
pub mod screenshot;
pub mod scrolling;
pub mod settings;
pub mod split;
pub mod ui;

pub use screenshot::{PixelRect, Screenshot};

/// The harness: every `--debug-…` flag Cropmark knows (see `debug`). Drawer passes them on.
pub fn run_debug(args: &[String]) -> i32 {
    debug::run(args)
}