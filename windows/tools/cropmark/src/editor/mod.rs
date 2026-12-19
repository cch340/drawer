//! The editor that opens after a capture: a toolbar, the screenshot with its annotations on a
//! zoomable canvas, and a floating tool palette. Port of the Mac `EditorWindowController` and
//! `EditorCanvasView`.
//!
//! - `view`: zoom and the image ↔ screen transform
//! - `history`: the undoable document state
//! - `tiles`: the rendered image as GPU textures, re-rendered only where it changed
//! - `canvas`: tools, mouse and keys, in image pixels (no egui)
//! - `palette`: the floating tool palette
//! - `text_field`: the field text is typed into, Pinyin included
//! - `script`: scripted input for the harness (`--script`)
//! - `split_ui`: Split into rows (cut lines on the screenshot, sent to Clipmark)
//! - `window`: the editor window itself

pub mod canvas;
pub mod history;
pub mod palette;
pub mod script;
pub mod split_ui;
pub mod text_field;
pub mod tiles;
pub mod view;
pub mod window;
