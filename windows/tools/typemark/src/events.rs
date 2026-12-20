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
    /// Put back what was on the clipboard before a snippet was pasted.
    RestoreClipboard,
    OpenSnippets,
}

/// An abbreviation just typed, waiting to be replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub found: Match,
    /// The key held back from the app (the abbreviation's last character, or the separator),
    /// and its virtual key, to type it again if nothing expands after all.
    pub held: (char, u16),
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
