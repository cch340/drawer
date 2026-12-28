//! Everything that happens in Clipmark arrives as a `ClipEvent` on the winit event loop.

use drawer_shell::host::HostSignal;
use winit::window::WindowId;

#[derive(Debug)]
pub enum ClipEvent {
    /// Wake the loop so it re-checks timers and repaints.
    Wake,
    CloseWindow(WindowId),
    Repaint(WindowId),
    GpuLost(u64),
    /// The history shortcut was pressed (its registration id).
    HotKey(i32),
    /// An older standalone Clipmark.exe was started while Drawer runs: show the history.
    AlreadyRunning,
    ThemeChanged,
    /// The clipboard changed; read it.
    ClipboardChanged,
    /// The clipboard was busy: read it again (attempt number).
    ReadAgain(u32),
    /// A menu item was chosen (Clipmark's are in Drawer's tray menu).
    Menu(tray_icon::menu::MenuId),
    ShowPopup,
    /// Hide the history; `refocus` gives the focus back to the app it opened over.
    HidePopup { refocus: bool },
    /// Paste clip `id` into the app the history opened over. `plain`: text only.
    Paste { id: i64, plain: bool },
    /// A clip was chosen in Drawer's panel: paste it into this window (an HWND as a number), or
    /// only copy it when there's none.
    PasteInto { id: i64, target: Option<isize> },
    /// Drawer's panel: open the history over this window, with a search for `text`.
    SearchFor { text: String, target: Option<isize> },
    /// Type Ctrl+V, once the target app has the focus again.
    SendPaste,
    SetPinned(i64, bool),
    Delete(i64),
    /// Move a collection's row up (-1) or down (1).
    MoveInCollection { id: i64, by: i64 },
    /// Paste in order: paste this row, then each Ctrl+V pastes the next one in its collection.
    StartQueue { from: i64 },
    /// The keyboard hook saw a paste (or Esc) while pasting in order.
    QueueKey(drawer_win::keyhook::HookKey),
    /// Put the next row on the clipboard.
    QueueNext,
    /// Stop pasting in order.
    StopQueue,
    /// Replace text clip `id` with `text` (edited in the history).
    EditText { id: i64, text: String },
    /// Open image clip `id` in Cropmark's editor; the edited picture replaces it.
    EditImage(i64),
    /// Make a Typemark snippet of text clip `id` (Drawer passes it on).
    SaveAsSnippet(i64),
    /// Read the text of a collection's rows again (right-click on its chip; Cropmark does it).
    RereadCollection(i64),
    /// Delete a collection and its rows (right-click on its chip).
    DeleteCollection(i64),
    /// Text actions: look whether what it waits for has happened.
    ActionStep,
    /// Text actions were chosen in Drawer's panel: as if their shortcut was pressed.
    StartActions,
    /// The text actions panel was answered. `refocus` gives the focus back to the app.
    ActionDone { answer: Answer, refocus: bool },
    /// Put back what was on the clipboard before a result was pasted.
    RestoreClipboard,
}

/// What the text actions panel was closed with.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Answer {
    Nothing,
    /// Put this in place of the selection.
    Replace(String),
    Copy(String),
    /// Open the history with the clips that have this.
    Search(String),
}

impl From<HostSignal> for ClipEvent {
    fn from(signal: HostSignal) -> ClipEvent {
        match signal {
            HostSignal::CloseWindow(id) => ClipEvent::CloseWindow(id),
            HostSignal::Repaint(id) => ClipEvent::Repaint(id),
            HostSignal::GpuLost(generation) => ClipEvent::GpuLost(generation),
        }
    }
}

const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<ClipEvent>();
};
