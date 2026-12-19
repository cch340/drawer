//! The egui side shared by Drawer's Windows tools: a host for a tool's windows (one wgpu
//! device for all of them, shared between tools and surviving GPU resets), the Windows 11
//! look, Settings-style widgets, the shortcut recorder, and how tools talk to the event loop
//! and to Drawer.

pub mod host;
pub mod proxy;
pub mod recorder;
pub mod rect;
pub mod style;
pub mod theme;
pub mod tool;
pub mod widgets;

pub use proxy::Proxy;
pub use rect::PixelRect;
