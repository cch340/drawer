//! The egui side shared by Drawer's Windows tools: a host for a tool's windows (one wgpu
//! device for all of them, shared between tools and surviving GPU resets), the Windows 11
//! look, Settings-style widgets, the shortcut recorder, choosing an area of the screen (monitors, frozen
//! pictures, the drag), see-through windows drawn in software, and how tools talk to the event loop
//! and to Drawer.

// The 4-byte pixel loops read clearly with chunks_exact (Cropmark, where they come from, too).
#![allow(clippy::chunks_exact_to_as_chunks)]

pub mod area;
pub mod host;
pub mod layered;
pub mod marks;
pub mod proxy;
pub mod recorder;
pub mod rect;
pub mod screen;
pub mod style;
pub mod theme;
pub mod tool;
pub mod widgets;
pub mod windows_list;

pub use proxy::Proxy;
pub use rect::PixelRect;
