//! Clipmark for Windows: a clipboard history in the tray. It keeps what you copy (text,
//! images, files), and a shortcut opens a searchable list that pastes back into the app you
//! were using. It runs inside Drawer, next to Cropmark. See `windows/README.md`.

pub mod actions;
pub mod actions_panel;
pub mod app;
pub mod capture;
pub mod debug;
pub mod events;
pub mod host;
pub mod model;
pub mod paste;
pub mod popup;
pub mod queue_panel;
pub mod search;
pub mod settings;
pub mod store;
pub mod tray;

/// The harness: every `--debug-` flag Clipmark knows (see `debug`). Drawer passes them on.
pub fn run_debug(args: &[String]) -> i32 {
    debug::run(args)
}
