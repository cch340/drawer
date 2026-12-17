//! The egui side shared by Drawer's Windows tools: a host for a tool's windows (one wgpu
//! device for all of them, surviving GPU resets), the Windows 11 look, and pixel rectangles.

pub mod host;
pub mod rect;
pub mod theme;

pub use rect::PixelRect;
