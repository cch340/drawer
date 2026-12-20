//! Typemark for Windows: text replacement. Type an abbreviation (`;addr`) in any app and it
//! turns into its text, with the date, the clipboard or the cursor's place filled in. It runs
//! inside Drawer, next to Cropmark and Clipmark. Windows only: macOS has text replacement of
//! its own. See `windows/tools/typemark/README.md`.

pub mod app;
pub mod debug;
pub mod engine;
pub mod events;
pub mod form;
pub mod host;
pub mod import;
pub mod library;
pub mod manager;
pub mod matcher;
pub mod render;
pub mod rich;
pub mod search;
pub mod settings;
pub mod tray;

/// Clipmark's marker for clipboard writes it should ignore. Typemark's paste of a long snippet
/// carries it, so the snippet doesn't land in the clipboard history (Drawer's tests check it
/// matches `clipmark::capture::OWN_MARKER`).
pub const CLIPMARK_MARKER: &str = "Clipmark.OwnPaste";

/// The harness: every `--debug-` flag Typemark knows (see `debug`). Drawer passes them on.
pub fn run_debug(args: &[String]) -> i32 {
    debug::run(args)
}
