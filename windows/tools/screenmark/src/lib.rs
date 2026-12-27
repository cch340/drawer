//! Screenmark: screen recording. Part of a screen (or all of it), the computer's sound and the
//! microphone into an MP4, using what Windows has: Windows.Graphics.Capture, WASAPI and Media
//! Foundation. `docs/modules/screenmark.md` says how the pieces fit.

pub mod app;
pub mod bar;
pub mod camera;
pub mod check;
pub mod clock;
pub mod compose;
pub mod compress;
pub mod compressor;
pub mod debug;
pub mod editor;
pub mod effects;
pub mod encoder;
pub mod events;
pub mod export;
pub mod files;
pub mod frame;
pub mod hlg;
pub mod host;
pub mod mixer;
pub mod mp4;
pub mod motion;
pub mod panel;
pub mod pattern;
pub mod picker;
pub mod player;
pub mod pointer;
pub mod reader;
pub mod recorder;
pub mod screen;
pub mod settings;
pub mod sound;
pub mod text;
pub mod track;
pub mod tracker;
pub mod tray;

pub use debug::run as run_debug;
