//! Everything that happens in Screenmark arrives as a `RecEvent` on the event loop.

use crate::recorder::{Recording, Report};
use drawer_shell::PixelRect;
use drawer_shell::host::HostSignal;
use std::path::PathBuf;
use winit::window::WindowId;

/// A finished recording, with what the panel shows of it.
#[derive(Clone, Debug)]
pub struct Finished {
    pub path: PathBuf,
    pub seconds: f64,
    pub size: (u32, u32),
    pub bytes: u64,
    pub picture: Option<image::RgbaImage>,
    /// Found after Drawer was cut off while recording.
    pub rescued: bool,
    /// Made by the editor.
    pub edited: bool,
    /// Made smaller: how many bytes the original has.
    pub was: Option<u64>,
}

#[derive(Debug)]
pub enum RecEvent {
    /// Wake the loop so it re-checks timers and repaints.
    Wake,
    CloseWindow(WindowId),
    Repaint(WindowId),
    GpuLost(u64),
    /// A shortcut was pressed (its registration id).
    HotKey(i32),
    /// A menu item was chosen (Screenmark's are in Drawer's tray menu).
    Menu(tray_icon::menu::MenuId),

    /// The picker: an area of the screen (virtual-screen pixels), or `None` (cancelled).
    Picked(Option<PixelRect>),
    /// The bar's buttons.
    ChangeArea,
    Record,
    Cancel,
    TogglePause,
    Stop,
    Discard,
    /// Chosen in Drawer's panel: begin, as the shortcuts do, or one of the menu's items.
    Begin { full_screen: bool },
    ChooseFile,
    ChooseToCompress,
    OpenFolder,
    /// The countdown's next second.
    Count,
    /// The recorder is running, or why it isn't. `session` tells an old answer from a new one.
    Started { session: u64, result: Result<Recording, String> },
    /// Look whether the recorder is still running.
    Check,
    Saved { report: Option<Report>, result: Result<Finished, String> },
    /// A recording found cut off at start: finished now, or why not.
    Rescued(Result<Finished, String>),

    /// While recording: the mouse, and a shortcut pressed.
    Pointer(crate::pointer::Seen),
    Shortcut(drawer_win::shortcut::Shortcut),
    /// The camera's bubble.
    CameraPicture,
    CameraFailed(String),
    MoveCamera,
    ResizeCamera,

    /// The finished recording's panel.
    Copy,
    ShowInFolder,
    Play,
    Delete,
    DragOut,
    ClosePanel,
    /// Open the panel's recording in the editor.
    Edit,
    /// Open this file in the editor (`None`: nothing was chosen).
    EditFile(Option<PathBuf>),
    /// Make this video smaller (`None`: nothing was chosen).
    CompressFile(Option<PathBuf>),
    Compressed { window: WindowId, result: Result<Finished, String> },
    /// An editor's export ended.
    Exported { window: WindowId, result: Result<Finished, String> },
}

impl From<HostSignal> for RecEvent {
    fn from(signal: HostSignal) -> RecEvent {
        match signal {
            HostSignal::CloseWindow(id) => RecEvent::CloseWindow(id),
            HostSignal::Repaint(id) => RecEvent::Repaint(id),
            HostSignal::GpuLost(generation) => RecEvent::GpuLost(generation),
        }
    }
}

const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<RecEvent>();
};
