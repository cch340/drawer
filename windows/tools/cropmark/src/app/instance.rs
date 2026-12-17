//! One Cropmark at a time. A second launch (for example, Windows opening a `cropmark://`
//! link) hands its link to the running instance and exits.
//!
//! The mechanism is shared (`drawer_win::instance`): the running instance owns a hidden window
//! of class `CropmarkMessageWindow`, which receives global shortcut presses, links from second
//! launches and theme changes. Here they become `AppEvent`s.

use super::events::AppEvent;
use drawer_win::instance::{self as shared, ShellMessage};
use winit::event_loop::EventLoopProxy;

pub use drawer_win::instance::{Instance, MessageWindow};

const MUTEX: &str = r"Local\Cropmark.SingleInstance";
const WINDOW_CLASS: &str = "CropmarkMessageWindow";

pub fn acquire() -> Instance {
    shared::acquire(MUTEX)
}

/// Hands `link` (or "I was opened again") to the running instance.
pub fn forward_to_primary(link: Option<&str>) -> bool {
    shared::forward_to_primary(WINDOW_CLASS, link)
}

pub fn create_message_window(proxy: EventLoopProxy<AppEvent>) -> MessageWindow {
    shared::create_message_window(WINDOW_CLASS, "Cropmark", move |message| {
        let event = match message {
            ShellMessage::HotKey(id) => AppEvent::HotKey(id),
            ShellMessage::Link(link) => AppEvent::Link(link),
            ShellMessage::AlreadyRunning => AppEvent::AlreadyRunning,
            ShellMessage::ThemeChanged => AppEvent::ThemeChanged,
            // Cropmark doesn't watch the clipboard.
            ShellMessage::ClipboardChanged => return,
        };
        let _ = proxy.send_event(event);
    })
}
