//! Everything that happens in Typemark arrives as a `TypeEvent` on the event loop.

use crate::matcher::Match;
use drawer_shell::host::HostSignal;
use winit::window::WindowId;

#[derive(Debug)]
pub enum TypeEvent {
    /// Wake the loop so it re-checks timers and repaints.
    Wake,
    CloseWindow(WindowId),
    Repaint(WindowId),
    GpuLost(u64),
    /// A shortcut was pressed (its registration id).
    HotKey(i32),
    /// A menu item was chosen (Typemark's are in Drawer's tray menu).
    Menu(tray_icon::menu::MenuId),
    /// The keyboard watcher found an abbreviation and held its last key back.
    Expand(Pending),
    /// For the log: keys went to this app (its file name), and how many keys came as
    /// characters and as resets since the last report. Never which keys.
    TypingIn { app: String, chars: u32, resets: u32 },
    /// The fill-in form was answered: the values to fill in, or `None` to leave the
    /// abbreviation as typed. `refocus`: go back to the app it was typed in (false when
    /// another window was clicked).
    FormDone { values: Option<std::collections::HashMap<String, String>>, refocus: bool },
    /// A sentence just finished typing, for suggestions (only while they're on; counted in
    /// memory, never written down).
    Phrase(String),
    /// Snippets window: import Beeftext's snippets from where it keeps them.
    ImportBeeftext,
    /// Snippets window: choose a file to import, or where to export.
    ChooseImport,
    ChooseExport,
    /// The file chosen (`None`: cancelled).
    ImportFrom(Option<std::path::PathBuf>),
    ExportTo(Option<std::path::PathBuf>),
    /// The search popup was answered: the snippet chosen, or `None` (closed). `refocus`: go
    /// back to the app that was in front (false when another window was clicked).
    Picked { id: Option<u64>, refocus: bool },
    /// Snippets window: copy this snippet's text, after asking for its blanks.
    Copy(u64),
    /// A snippet was chosen in Drawer's panel: put it into this window (an HWND as a number),
    /// after asking for its blanks.
    PutIn { id: u64, target: isize },
    /// The app the abbreviation was typed in has the focus again: finish what the form began.
    FinishFill,
    /// Put back what was on the clipboard before a snippet was pasted.
    RestoreClipboard,
    OpenSnippets,
    /// Open the search popup, as its shortcut does.
    OpenSearch,
}

/// An abbreviation just typed, waiting to be replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub found: Match,
    /// The key held back from the app (the abbreviation's last character, or the separator),
    /// and its virtual key, to type it again if nothing expands after all.
    pub held: Option<(char, u16)>,
    /// The window it was typed in (an HWND as a number).
    pub window: isize,
}

impl From<HostSignal> for TypeEvent {
    fn from(signal: HostSignal) -> TypeEvent {
        match signal {
            HostSignal::CloseWindow(id) => TypeEvent::CloseWindow(id),
            HostSignal::Repaint(id) => TypeEvent::Repaint(id),
            HostSignal::GpuLost(generation) => TypeEvent::GpuLost(generation),
        }
    }
}

const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<TypeEvent>();
};
