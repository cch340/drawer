//! Everything that happens in the app arrives as an `AppEvent` on the winit event loop:
//! shortcuts, tray clicks, links, results from worker threads, and requests from windows.
//! It must be `Send`, because worker threads post events through the loop's proxy.

use super::commands::Command;
use crate::Screenshot;
use crate::ui::toast::ToastContent;
use std::path::PathBuf;
use std::time::Duration;
use winit::window::WindowId;

#[derive(Debug)]
pub enum AppEvent {
    /// Wake the loop so it re-checks timers and repaints.
    Wake,
    /// A window asked to close (or its close was confirmed).
    CloseWindow(WindowId),
    /// Repaint a window soon.
    Repaint(WindowId),
    /// Input or a timer tick for a software-drawn layered window (toast, pin, border).
    Layered { id: u32, input: crate::ui::layered::LayeredInput },

    /// Start a command after `delay`, then show a "Capturing in N…" countdown of `countdown` seconds.
    Run { command: Command, delay: Duration, countdown: u32 },
    /// One countdown step (internal).
    Countdown { command: Command, remaining: u32 },
    /// Start a command now (internal).
    StartNow(Command),
    /// A `cropmark://` link, from the command line or a second launch.
    Link(String),
    /// An older standalone Cropmark.exe was started while Drawer runs.
    AlreadyRunning,
    /// A global shortcut was pressed (its registration id).
    HotKey(i32),
    /// A menu item was chosen: one of Cropmark's in the tray menu, or a pin's.
    Menu(tray_icon::menu::MenuId),
    /// Windows switched between light and dark.
    ThemeChanged,
    CloseAllPins,
    Toast(ToastContent),
    /// A finished capture, to handle as Settings › After capturing says.
    Deliver(Screenshot),
    /// The selection overlay on one monitor finished.
    OverlayDone { monitor: usize, outcome: crate::overlay::window::OverlayOutcome },
    /// Read the text and codes in an image, then copy them.
    CopyText(Screenshot),
    /// Copy Text's result, from its worker thread.
    OcrDone(crate::capture::ocr::TextResult),
    /// Open a capture in a new editor window.
    OpenEditor(Screenshot),
    /// Pin an image on screen (until pins exist, it's copied).
    Pin(Screenshot),
    /// The editor's Save dialog closed: where to write, or `None` if cancelled. Goes to that
    /// editor if it's still open.
    SaveChosen { window: WindowId, path: Option<PathBuf> },
    /// Progress of a scrolling capture, from its worker thread.
    ScrollUpdate { outcome: crate::scrolling::stitcher::Outcome, height: u32, problem: Option<String> },
    /// The scrolling capture is over: keep the stitched image or drop it.
    ScrollFinish { keep: bool },
    /// Split into rows finished reading the rows: for Clipmark (through Drawer).
    RowsReady(crate::split::RowBatch),
    /// A collection's rows were read again: for Clipmark (through Drawer).
    RowsReread(crate::reread::Reread),
    /// An editor measured how wide it must be to show its whole toolbar and palette (points):
    /// its window may not be made narrower.
    EditorMinWidth { window: WindowId, width: f32 },
    /// Open a Clipmark image in a new editor, to edit and send back (clip id).
    OpenClipEditor { clip: i64, shot: Screenshot },
    /// The editor finished a Clipmark image: it replaces clip `clip` (through Drawer).
    ClipEdited { clip: i64, image: image::RgbaImage },
    /// wgpu reported this graphics device lost (a driver update or a GPU reset): the host makes
    /// a new one if it's still the current one.
    GpuLost(u64),
}

const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<AppEvent>();
};

/// What the shared window host asks of Cropmark.
impl From<super::host::HostSignal> for AppEvent {
    fn from(signal: super::host::HostSignal) -> AppEvent {
        use super::host::HostSignal;
        match signal {
            HostSignal::CloseWindow(id) => AppEvent::CloseWindow(id),
            HostSignal::Repaint(id) => AppEvent::Repaint(id),
            HostSignal::GpuLost(generation) => AppEvent::GpuLost(generation),
        }
    }
}
