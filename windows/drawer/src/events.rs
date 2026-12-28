//! Everything that happens in Drawer arrives as a `DrawerEvent` on the one event loop: each
//! tool's own events, wrapped, and Drawer's.

use drawer_shell::host::HostSignal;
use crate::launcher::{Answer, Feature};
use std::path::PathBuf;
use winit::window::WindowId;

pub use clipmark::events::ClipEvent;
pub use cropmark::app::events::AppEvent;
pub use screenmark::events::RecEvent;
pub use typemark::events::TypeEvent;

#[derive(Debug)]
pub enum DrawerEvent {
    Cropmark(AppEvent),
    Clipmark(ClipEvent),
    Typemark(TypeEvent),
    Screenmark(RecEvent),
    Shell(ShellEvent),
}

/// Drawer's own events: its tray, its message window and its Settings window.
#[derive(Debug)]
pub enum ShellEvent {
    /// Wake the loop so it re-checks timers and repaints.
    Wake,
    CloseWindow(WindowId),
    Repaint(WindowId),
    GpuLost(u64),
    /// A menu item was chosen: Drawer's, a tool's in the tray menu, or a Cropmark pin's.
    Menu(tray_icon::menu::MenuId),
    /// A link from a second launch (`Drawer.exe cropmark://area`).
    Link(String),
    /// Drawer was started again while running: open the panel.
    AlreadyRunning,
    /// Drawer's shortcut was pressed: open the panel, or close it.
    HotKey,
    /// The panel was answered: what to start or open, or `None` (closed). `refocus`: go back to
    /// the app it opened over (false when another window was clicked).
    LauncherDone { answer: Option<Box<Answer>>, refocus: bool },
    /// The panel shows a file beside its list now, or no longer: it needs more or less room.
    PanelPreview(bool),
    /// More apps, files, texts or icons were read for the panel.
    PanelChanged,
    /// Something chosen in the panel couldn't be opened: its name, and why.
    OpenFailed { name: String, why: String },
    /// Start a feature chosen in the panel, now that it's gone.
    Start(Feature),
    /// Windows switched between light and dark.
    ThemeChanged,
    /// Settings' folder picker closed: the folder, or `None` if cancelled. Goes to that
    /// window if it's still open.
    FolderChosen { window: WindowId, path: Option<PathBuf> },
    /// Settings: restart File Explorer so it lets go of Win+V, then register it again.
    RestartExplorer,
    /// Register Clipmark's shortcuts again (after Explorer restarts, Win+V may be free).
    RegisterAgain,
    /// Settings' Import…: the chosen file's bytes, or why it couldn't be read (empty: cancelled).
    TransferRead { window: WindowId, data: Result<Vec<u8>, String> },
    /// Settings' Import…: the file, opened (or why not).
    TransferOpened { window: WindowId, result: Box<Result<crate::transfer::TransferFile, crate::transfer::Failure>> },
    /// Settings' Export…: what was written, or why not (empty: cancelled).
    TransferWritten { window: WindowId, result: Result<String, String> },
    /// Settings › Permissions: install with the permission to work over administrator apps.
    SetUpAccess,
    /// That install finished: `Err(None)` when the person said no to Windows.
    AccessSetUp(Result<(), Option<String>>),
    /// Setup or the uninstaller asks Drawer to quit.
    Quit,
    /// Settings › Sync: a button.
    Sync(crate::sync::runner::Ask),
    /// What Google or its Drive answered, to the job with this number.
    SyncAnswered(u64, Box<crate::sync::runner::Answer>),
    /// Look for a new version now: the menu's or Settings' button.
    CheckForUpdates,
    /// See whether the daily look is due.
    DailyCheck,
    /// The person was asked about looking once a day.
    DailyUpdates(bool),
    UpdateChecked { daily: bool, result: Box<Result<Option<crate::updates::Offer>, String>> },
    /// Settings: download and install the version that's available.
    InstallUpdate,
    /// How far the download is, from 0 to 1.
    UpdateProgress(f32),
    /// It's in place and starting: `Err(None)` when the person said no to Windows.
    UpdateInstalled(Result<(), Option<String>>),
}

impl From<HostSignal> for ShellEvent {
    fn from(signal: HostSignal) -> ShellEvent {
        match signal {
            HostSignal::CloseWindow(id) => ShellEvent::CloseWindow(id),
            HostSignal::Repaint(id) => ShellEvent::Repaint(id),
            HostSignal::GpuLost(generation) => ShellEvent::GpuLost(generation),
        }
    }
}

const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<DrawerEvent>();
};
