//! Text actions, the part that touches other apps: reading the selection, showing the panel over
//! it, and putting the result back.
//!
//! - Windows has no way to ask any app for its selection, so it's copied: Ctrl+C is typed into
//!   the app, the copy read, and what was on the clipboard put back at once. None of that joins
//!   the history.
//! - The keys of the shortcut must be let go first. A letter still held repeats, and would be
//!   typed over the selection.
//! - In a terminal Ctrl+C stops the running program when nothing is selected, so there (and when
//!   nothing is selected elsewhere) the text already on the clipboard is used, and results are
//!   only copied.

use super::{App, PASTE_DELAY};
use crate::actions::for_clipboard;
use crate::actions_panel::{ActionsPanel, SIZE, Source};
use crate::capture::OWN_MARKER;
use crate::events::ClipEvent;
use crate::host::{WindowKind, WindowSpec};
use drawer_shell::PixelRect;
use drawer_win::clipboard::{self, Data, Snapshot};
use drawer_win::{clock, focus, input};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

/// How often the next step is looked at.
const STEP: Duration = Duration::from_millis(15);
/// How long the shortcut's keys may be held.
const RELEASE_WITHIN: Duration = Duration::from_secs(3);
/// How long the app gets to copy. Past it, nothing was selected.
const COPY_WITHIN: Duration = Duration::from_millis(600);
/// How long after pasting a result what was on the clipboard goes back.
const RESTORE_AFTER: Duration = Duration::from_millis(600);
/// Images on the clipboard up to this size are put back.
const MAX_IMAGE: usize = 64 * 1024 * 1024;

/// Text actions under way: at most one of these at a time.
pub(super) enum Stage {
    /// The shortcut was pressed; waiting for its keys to be let go.
    Release { target: HWND, until: Instant },
    /// Ctrl+C was typed; waiting for the clipboard to change from `before`.
    Copying { target: HWND, saved: Snapshot, before: u32, until: Instant },
    /// The panel is open.
    Open { target: HWND, window: WindowId },
    /// The result goes in as soon as the app has the focus back.
    Putting { target: HWND, text: String },
}

/// An app that was asked to copy its selection. Some write a copy in two goes, or only after
/// `COPY_WITHIN`; neither is a copy the person made.
pub(super) struct Asked {
    app: String,
    /// What was selected, once it's been read.
    text: Option<String>,
    until: Instant,
}

impl Asked {
    /// Whether a copy of `text` from `app` is only what was asked for.
    pub(super) fn explains(&self, app: &str, text: Option<&str>, now: Instant) -> bool {
        now < self.until && app.eq_ignore_ascii_case(&self.app) && (self.text.is_none() || self.text.as_deref() == text)
    }
}

/// How long after asking for a copy one may still be only that.
const LATE_WITHIN: Duration = Duration::from_secs(2);

/// Terminals by their file names. The old console window is known by its class instead.
const TERMINALS: [&str; 20] = [
    "WindowsTerminal.exe", "OpenConsole.exe", "conhost.exe", "cmd.exe", "powershell.exe", "pwsh.exe", "wezterm-gui.exe", "alacritty.exe", "mintty.exe", "putty.exe",
    "kitty.exe", "Hyper.exe", "Tabby.exe", "ConEmu.exe", "ConEmu64.exe", "MobaXterm.exe", "SecureCRT.exe", "Termius.exe", "warp.exe", "rio.exe",
];

/// Whether Ctrl+C may stop a program in this window, by its app and window class.
fn is_terminal(app: &str, class: &str) -> bool {
    class == "ConsoleWindowClass" || class == "CASCADIA_HOSTING_WINDOW_CLASS" || TERMINALS.iter().any(|t| t.eq_ignore_ascii_case(app))
}

impl App {
    /// Whether a clipboard change is Text actions reading the selection, not a copy to keep.
    pub(super) fn is_reading_selection(&self) -> bool {
        matches!(self.actions, Some(Stage::Copying { .. }))
    }

    /// The Text actions shortcut was pressed.
    pub(super) fn start_actions(&mut self) {
        match &self.actions {
            Some(Stage::Open { .. }) => return self.action_done(None, false, true),
            Some(_) => return,
            None if self.popup_visible => return,
            None => {}
        }
        // A result still on its way to being replaced by what was on the clipboard before it.
        self.restore_clipboard();
        let Some(target) = input::foreground_window() else { return };
        input::mask_modifiers();
        self.actions = Some(Stage::Release { target, until: Instant::now() + RELEASE_WITHIN });
        self.scheduler.add(Instant::now(), ClipEvent::ActionStep);
    }

    /// Looks whether what the current stage waits for has happened.
    pub(super) fn action_step(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        match self.actions.take() {
            Some(Stage::Release { target, until }) => {
                let held = self.shared.settings.actions_shortcut.is_some_and(|s| input::shortcut_held(s.key().vk));
                if held && now < until {
                    self.actions = Some(Stage::Release { target, until });
                    self.scheduler.add(now + STEP, ClipEvent::ActionStep);
                } else if !held && input::foreground_window() == Some(target) {
                    self.read_selection(target, el);
                }
            }
            Some(Stage::Copying { target, saved, before, until }) => {
                // Changed, but maybe still being written: an emptied clipboard isn't the copy yet.
                let copied = (clipboard::sequence_number() != before).then(|| clipboard::read(None, 0).ok()).flatten().filter(|s| !s.formats.is_empty());
                match copied {
                    Some(copy) => {
                        self.last_sequence = clipboard::sequence_number();
                        put_back(&saved);
                        if let Some(asked) = &mut self.asked_to_copy {
                            asked.text.clone_from(&copy.text);
                        }
                        let (source, text) = if copy.private {
                            (Source::Nothing("The app marked this text private, so it's left alone.".into()), String::new())
                        } else {
                            (Source::Selection, copy.text.unwrap_or_default())
                        };
                        self.open_actions(el, target, source, &text, None);
                    }
                    None if now < until => {
                        self.actions = Some(Stage::Copying { target, saved, before, until });
                        self.scheduler.add(now + STEP, ClipEvent::ActionStep);
                    }
                    None => {
                        if clipboard::sequence_number() != before {
                            put_back(&saved);
                        }
                        self.open_with_clipboard(el, target, saved);
                    }
                }
            }
            Some(Stage::Putting { target, text }) => self.put_result(target, &text),
            other => self.actions = other,
        }
    }

    /// Copies the selection of the app in front, or says why not.
    fn read_selection(&mut self, target: HWND, el: &ActiveEventLoop) {
        let app = input::process_name(target).unwrap_or_default();
        let stay_out = if self.shared.settings.ignores_app(&app) {
            Some(format!("{app} is one of the apps Clipmark leaves alone (Settings › Clipmark)."))
        } else if focus::focus_is_password() {
            Some("This is a password field, so it's left alone.".to_string())
        } else {
            None
        };
        if let Some(why) = stay_out {
            self.log(format_args!("text actions: stayed out of {app:?}"));
            return self.open_actions(el, target, Source::Nothing(why), "", None);
        }
        let Ok(saved) = clipboard::read(None, MAX_IMAGE) else {
            self.log(format_args!("text actions: the clipboard was busy"));
            return self.open_actions(el, target, Source::Nothing("Another app is using the clipboard. Try again in a moment.".into()), "", None);
        };
        if is_terminal(&app, &input::class_name(target)) || focus::focus_is_web_terminal() {
            return self.open_with_clipboard(el, target, saved);
        }
        let before = clipboard::sequence_number();
        input::send_copy();
        self.asked_to_copy = Some(Asked { app, text: None, until: Instant::now() + LATE_WITHIN });
        self.actions = Some(Stage::Copying { target, saved, before, until: Instant::now() + COPY_WITHIN });
        self.scheduler.add(Instant::now() + STEP, ClipEvent::ActionStep);
    }

    /// The panel over the text that was on the clipboard already.
    fn open_with_clipboard(&mut self, el: &ActiveEventLoop, target: HWND, saved: Snapshot) {
        // Nothing of a private copy was read, so there's no text in it here.
        self.open_actions(el, target, Source::Clipboard, &saved.text.unwrap_or_default(), None);
    }

    /// Opens the panel, where the history opens too. `at` places it exactly (the harness).
    pub(crate) fn open_actions(&mut self, el: &ActiveEventLoop, target: HWND, source: Source, text: &str, at: Option<PixelRect>) {
        if !self.enabled {
            return;
        }
        let rect = at.unwrap_or_else(|| {
            let (x, y) = input::cursor_position();
            let (area, scale) = input::work_area_at(x, y);
            let (w, h) = ((SIZE.0 * scale).round() as i32, (SIZE.1 * scale).round() as i32);
            let (left, top) = super::centered(w, h, (area.left, area.top, area.right, area.bottom));
            PixelRect { x: left, y: top, w: w as u32, h: h as u32 }
        });
        self.log(format_args!("text actions: {} characters, {}", text.chars().count(), match &source {
            Source::Selection => "selected",
            Source::Clipboard => "from the clipboard",
            Source::Nothing(_) => "none to work on",
        }));
        let spec = WindowSpec { title: "Clipmark: text actions".into(), rect, kind: WindowKind::Panel, focus: true };
        let hide = self.shared.settings.hide_from_capture;
        let content = Box::new(ActionsPanel::new(source, text, &clock::local_offset));
        match self.host.open_with(el, spec, content, &mut self.shared, &mut self.events, |hwnd| {
            drawer_win::exclude::set_excluded(hwnd, hide)
        }) {
            Ok(window) => {
                if self.live
                    && let Some(hwnd) = self.host.hwnd(window)
                {
                    input::bring_to_front(hwnd);
                }
                self.actions = Some(Stage::Open { target, window });
            }
            Err(e) => eprintln!("couldn't open text actions: {e}"),
        }
    }

    /// The panel was answered: `text` goes into the app in place of the selection, or on the
    /// clipboard; nothing when it was closed.
    pub(super) fn action_done(&mut self, text: Option<String>, replace: bool, refocus: bool) {
        let Some(Stage::Open { target, window }) = self.actions.take_if(|s| matches!(s, Stage::Open { .. })) else { return };
        self.host.close(window);
        if !self.live {
            println!("PICKED {}", text.map_or("nothing".into(), |t| format!("{}: {t}", if replace { "replace" } else { "copy" })));
            return;
        }
        if refocus && input::is_window(target) {
            input::bring_to_front(target);
        }
        match text {
            Some(text) if replace => {
                self.actions = Some(Stage::Putting { target, text });
                self.scheduler.add(Instant::now() + PASTE_DELAY, ClipEvent::ActionStep);
            }
            Some(text) => self.copy_result(&text),
            None => {}
        }
    }

    /// Pastes the result over the selection, keeping what was on the clipboard to put back.
    fn put_result(&mut self, target: HWND, text: &str) {
        if input::foreground_window() != Some(target) || focus::focus_is_password() {
            self.log(format_args!("text actions: the app didn't take the focus back, so the result was copied"));
            return self.copy_result(text);
        }
        let saved = clipboard::read(None, MAX_IMAGE);
        if let Err(e) = clipboard::write(&[Data::Text(&for_clipboard(text)), Data::Marker(OWN_MARKER)]) {
            self.log(format_args!("text actions: couldn't paste the result: {e}"));
            return;
        }
        let written = clipboard::sequence_number();
        input::send_paste();
        // If what was there couldn't be read, the result stays on the clipboard.
        if let Ok(saved) = saved {
            self.saved_clipboard = Some((saved, written));
            self.scheduler.add(Instant::now() + RESTORE_AFTER, ClipEvent::RestoreClipboard);
        }
    }

    /// An ordinary copy, which joins the history like any other.
    fn copy_result(&mut self, text: &str) {
        if let Err(e) = clipboard::write(&[Data::Text(&for_clipboard(text))]) {
            self.log(format_args!("text actions: couldn't copy the result: {e}"));
        }
    }

    /// Puts back what was on the clipboard before a result was pasted, unless something was
    /// copied since.
    pub(super) fn restore_clipboard(&mut self) {
        if let Some((saved, written)) = self.saved_clipboard.take()
            && clipboard::sequence_number() == written
        {
            put_back(&saved);
        }
    }

    /// Closes the panel, or gives up on what's under way (Clipmark or Text actions was switched off).
    pub(super) fn stop_actions(&mut self) {
        match self.actions.take() {
            Some(Stage::Open { window, .. }) => self.host.close(window),
            Some(Stage::Copying { saved, before, .. }) if clipboard::sequence_number() != before => put_back(&saved),
            _ => {}
        }
        self.restore_clipboard();
    }
}

/// Puts `saved` back on the clipboard, marked so that it doesn't join the history again. A
/// private copy isn't put back (`to_put_back` says why): the clipboard is left empty.
fn put_back(saved: &Snapshot) {
    let image = saved.image();
    let mut items = clipboard::to_put_back(saved, image.as_ref());
    if !items.is_empty() {
        items.push(Data::Marker(OWN_MARKER));
    }
    if let Err(e) = clipboard::write(&items) {
        eprintln!("couldn't put the clipboard back: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_or_second_copy_of_the_selection_is_known() {
        let now = Instant::now();
        let mut asked = Asked { app: "WINWORD.EXE".into(), text: None, until: now + LATE_WITHIN };
        assert!(asked.explains("winword.exe", Some("late"), now));
        asked.text = Some("selected".into());
        assert!(asked.explains("winword.exe", Some("selected"), now), "written twice");
        assert!(!asked.explains("winword.exe", Some("something else"), now), "the person copied that");
        assert!(!asked.explains("chrome.exe", Some("selected"), now));
        assert!(!asked.explains("winword.exe", Some("selected"), now + LATE_WITHIN));
    }

    #[test]
    fn terminals_are_known_by_app_or_window() {
        assert!(is_terminal("windowsterminal.exe", ""));
        assert!(is_terminal("python.exe", "ConsoleWindowClass"), "a console program's own window");
        assert!(!is_terminal("notepad.exe", "Notepad"));
        assert!(!is_terminal("", ""));
    }
}
