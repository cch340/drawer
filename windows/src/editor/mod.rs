//! The editor that opens after a capture: a toolbar, the screenshot with its annotations on a
//! zoomable canvas, and a floating tool palette. Port of the Mac `EditorWindowController` and
//! `EditorCanvasView`.
//!
//! - `view`: zoom and the image ↔ screen transform
//! - `history`: the undoable document state
//! - `tiles`: the rendered image as GPU textures, re-rendered only where it changed
//! - `canvas`: tools, mouse and keys, in image pixels (no egui)
//! - `palette`: the floating tool palette
//! - `window`: the editor window itself

pub mod canvas;
pub mod history;
pub mod palette;
pub mod tiles;
pub mod view;
pub mod window;
