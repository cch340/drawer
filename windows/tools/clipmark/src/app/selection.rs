//! Text actions, the part that touches other apps: reading the selection, showing the panel over
//! it, and putting the result back.
//!
//! - Windows has no way to ask any app for its selection, so it's copied: Ctrl+C is typed into
//!   the app, the copy read, and what was on the clipboard put back at once. None of that joins
//!   the history.
//! - The keys of the shortcut must be let go first. A letter still held repeats, and would be
//!   typed over the selection.
//! - An action with a shortcut of its own runs without the panel. What it did is said in a toast
//!   when it doesn't show in the text.
//! - In a terminal Ctrl+C stops the running program when nothing is selected, so there (and when
//!   nothing is selected elsewhere) the text already on the clipboard is used, and results are
//!   only copied.

use super::{App, PASTE_DELAY};
use crate::actions::{Action, Offset, for_clipboard, search_term};
use crate::actions_panel::{ActionsPanel, SIZE, Source, checked, replaces};
use crate::capture::OWN_MARKER;
use crate::events::{Answer, ClipEvent};
use crate::host::{WindowKind, WindowSpec};
use crate::popup::Popup;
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

/// Text actions under way: at most one of these at a time. `run`: the one action whose shortcut
/// was pressed; without one, the panel opens.
pub(super) enum Stage {
    /// The shortcut was pressed; waiting for its keys to be let go.
    Release { target: HWND, run: Option<Action>, until: Instant },
    /// Ctrl+C was typed; waiting for the clipboard to change from `before`.
    Copying { target: HWND, run: Option<Action>, saved: Snapshot, before: u32, until: Instant },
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

/// What a single action, run without the panel, comes to.
#[derive(PartialEq, Debug)]
enum Doing {
    Replace(String),
    /// Copy the text, then say this.
    Copy { text: String, title: String, detail: String },
    Search(String),
    /// There's nothing to do: why.
    Say(String),
}

/// What `action` comes to over `text`. `read_only`: the text can't be changed where it is.
fn doing(action: Action, source: Source, text: &str, read_only: bool, offset: Offset) -> Doing {
    if action == Action::Search {
        // Without a selection, the history opens as it always does.
        return Doing::Search(if source == Source::Selection { search_term(text).unwrap_or_default() } else { String::new() });
    }
    let (source, text) = checked(source, text);
    if let Source::Nothing(why) = source {
        return Doing::Say(why);
    }
    let Some(outcome) = action.apply(&text, offset) else { return Doing::Say(action.nothing().into()) };
    if replaces(&source, &outcome) && !read_only {
        return Doing::Replace(outcome.text);
    }
    let (title, detail) = if outcome.copy_only {
        (outcome.text.clone(), "Copied".to_string())
    } else if source == Source::Clipboard {
        ("Copied".into(), format!("Nothing was selected, so {} used the text you copied last", action.title()))
    } else {
        ("Copied".into(), "This text can't be changed here, so paste the result where you want it".into())
    };
    Doing::Copy { text: outcome.text, title, detail }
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

    /// The Text actions shortcut was pressed, or that of one action (`run`).
    pub(super) fn start_actions(&mut self, run: Option<Action>) {
        match &self.actions {
            Some(Stage::Open { .. }) => return self.close_actions(true),
            Some(_) => return,
            // Its own shortcut closes the history again, as the history's does.
            None if self.popup_visible && run == Some(Action::Search) => return self.hide_popup(true),
            None if self.popup_visible => return,
            None => {}
        }
        // A result still on its way to being replaced by what was on the clipboard before it.
        self.restore_clipboard();
        let Some(target) = input::foreground_window() else { return };
        input::mask_modifiers();
        self.actions = Some(Stage::Release { target, run, until: Instant::now() + RELEASE_WITHIN });
        self.scheduler.add(Instant::now(), ClipEvent::ActionStep);
    }

    /// Looks whether what the current stage waits for has happened.
    pub(super) fn action_step(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        match self.actions.take() {
            Some(Stage::Release { target, run, until }) => {
                let settings = &self.shared.settings;
                let shortcut = run.map_or(settings.actions_shortcut, |a| settings.action_shortcuts.get(&a).copied());
                let held = shortcut.is_some_and(|s| input::shortcut_held(s.key().vk));
                if held && now < until {
                    self.actions = Some(Stage::Release { target, run, until });
                    self.scheduler.add(now + STEP, ClipEvent::ActionStep);
                } else if !held && input::foreground_window() == Some(target) {
                    self.read_selection(target, run, el);
                }
            }
            Some(Stage::Copying { target, run, saved, before, until }) => {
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
                        self.got_text(el, target, run, source, &text);
                    }
                    None if now < until => {
                        self.actions = Some(Stage::Copying { target, run, saved, before, until });
                        self.scheduler.add(now + STEP, ClipEvent::ActionStep);
                    }
                    None => {
                        if clipboard::sequence_number() != before {
                            put_back(&saved);
                        }
                        // Nothing of a private copy was read, so there's no text in it here.
                        self.got_text(el, target, run, Source::Clipboard, &saved.text.unwrap_or_default());
                    }
                }
            }
            Some(Stage::Putting { target, text }) => self.put_result(target, &text),
            other => self.actions = other,
        }
    }

    /// Copies the selection of the app in front, or says why not.
    fn read_selection(&mut self, target: HWND, run: Option<Action>, el: &ActiveEventLoop) {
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
            return self.got_text(el, target, run, Source::Nothing(why), "");
        }
        let Ok(saved) = clipboard::read(None, MAX_IMAGE) else {
            self.log(format_args!("text actions: the clipboard was busy"));
            return self.got_text(el, target, run, Source::Nothing("Another app is using the clipboard. Try again in a moment.".into()), "");
        };
        if is_terminal(&app, &input::class_name(target)) || focus::focus_is_web_terminal() {
            return self.got_text(el, target, run, Source::Clipboard, &saved.text.unwrap_or_default());
        }
        let before = clipboard::sequence_number();
        input::send_copy();
        self.asked_to_copy = Some(Asked { app, text: None, until: Instant::now() + LATE_WITHIN });
        self.actions = Some(Stage::Copying { target, run, saved, before, until: Instant::now() + COPY_WITHIN });
        self.scheduler.add(Instant::now() + STEP, ClipEvent::ActionStep);
    }

    /// The text is known, or why there's none: open the panel over it, or run the one action.
    fn got_text(&mut self, el: &ActiveEventLoop, target: HWND, run: Option<Action>, source: Source, text: &str) {
        let Some(action) = run else { return self.open_actions(el, target, source, text, None) };
        if !self.enabled {
            return;
        }
        let read_only = source == Source::Selection && focus::focus_is_read_only_page();
        self.log(format_args!("text actions: {action:?} over {} characters", text.chars().count()));
        match doing(action, source, text, read_only, &clock::local_offset) {
            Doing::Replace(text) => self.put_result(target, &text),
            Doing::Copy { text, title, detail } => {
                if self.copy_result(&text) {
                    self.say(title, detail, true);
                }
            }
            Doing::Search(text) => self.search_clips(el, Some(target), &text),
            Doing::Say(why) => self.say(action.title(), why, false),
        }
    }

    /// Opens the history over `target` with a search for `text`.
    pub(super) fn search_clips(&mut self, el: &ActiveEventLoop, target: Option<HWND>, text: &str) {
        self.show_popup(el, None);
        // The app the text was selected in, whatever has the focus just now.
        self.target = target;
        if let Some(id) = self.popup {
            if let Some(popup) = self.host.content_mut::<Popup>(id).filter(|_| !text.is_empty()) {
                popup.search_for(text);
            }
            self.host.request_repaint(id);
        }
    }

    fn say(&mut self, title: impl Into<String>, detail: impl Into<String>, copied: bool) {
        self.messages.push(super::Message { title: title.into(), detail: detail.into(), copied });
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

    /// Closes the panel without an answer.
    fn close_actions(&mut self, refocus: bool) {
        if let Some(Stage::Open { target, window }) = self.actions.take_if(|s| matches!(s, Stage::Open { .. })) {
            self.host.close(window);
            if refocus && self.live && input::is_window(target) {
                input::bring_to_front(target);
            }
        }
    }

    /// The panel was answered.
    pub(super) fn action_done(&mut self, answer: Answer, refocus: bool, el: &ActiveEventLoop) {
        let Some(Stage::Open { target, .. }) = self.actions else { return };
        if !self.live {
            println!("PICKED {answer:?}");
        }
        // The history takes the focus next, not the app.
        self.close_actions(refocus && !matches!(answer, Answer::Search(_)));
        if !self.live {
            return;
        }
        match answer {
            Answer::Replace(text) => {
                self.actions = Some(Stage::Putting { target, text });
                self.scheduler.add(Instant::now() + PASTE_DELAY, ClipEvent::ActionStep);
            }
            Answer::Copy(text) => {
                self.copy_result(&text);
            }
            Answer::Search(text) => self.search_clips(el, Some(target), &text),
            Answer::Nothing => {}
        }
    }

    /// Pastes the result over the selection, keeping what was on the clipboard to put back.
    fn put_result(&mut self, target: HWND, text: &str) {
        if input::foreground_window() != Some(target) || focus::focus_is_password() {
            self.log(format_args!("text actions: the app didn't take the focus back, so the result was copied"));
            if self.copy_result(text) {
                self.say("Copied", "The app didn't take the focus back, so paste the result yourself", true);
            }
            return;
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

    /// An ordinary copy, which joins the history like any other. Says so when it fails.
    fn copy_result(&mut self, text: &str) -> bool {
        let copied = clipboard::write(&[Data::Text(&for_clipboard(text))]);
        if let Err(e) = &copied {
            self.log(format_args!("text actions: couldn't copy the result: {e}"));
            self.say("Couldn't copy the result", "Another app is using the clipboard. Try again in a moment.", false);
        }
        copied.is_ok()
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
    fn one_action_replaces_copies_searches_or_says_why() {
        let over = |action, source, text: &str, read_only| doing(action, source, text, read_only, &|_| 0);
        assert_eq!(over(Action::Upper, Source::Selection, "abc", false), Doing::Replace("ABC".into()));
        let Doing::Copy { text, title, detail } = over(Action::Upper, Source::Selection, "abc", true) else { panic!("a page can't be changed") };
        assert!(text == "ABC" && title == "Copied" && detail.contains("can't be changed"));
        let Doing::Copy { detail, .. } = over(Action::Upper, Source::Clipboard, "abc", false) else { panic!("nothing to replace") };
        assert!(detail.contains("Nothing was selected"), "{detail}");
        let Doing::Copy { text, title, .. } = over(Action::Sum, Source::Selection, "1\r\n2", false) else { panic!("a total is copied") };
        assert!(text == "3" && title == "3", "the total shows");
        assert_eq!(over(Action::TidyJson, Source::Selection, "abc", false), Doing::Say(Action::TidyJson.nothing().into()));
        assert_eq!(over(Action::Upper, Source::Nothing("why".into()), "", false), Doing::Say("why".into()));

        assert_eq!(over(Action::Search, Source::Selection, "INV-1041\r\n", true), Doing::Search("INV-1041".into()));
        assert_eq!(over(Action::Search, Source::Clipboard, "copied before", false), Doing::Search(String::new()), "nothing selected: the whole history");
        assert_eq!(over(Action::Search, Source::Nothing("why".into()), "", false), Doing::Search(String::new()));
    }

    #[test]
    fn terminals_are_known_by_app_or_window() {
        assert!(is_terminal("windowsterminal.exe", ""));
        assert!(is_terminal("python.exe", "ConsoleWindowClass"), "a console program's own window");
        assert!(!is_terminal("notepad.exe", "Notepad"));
        assert!(!is_terminal("", ""));
    }
}
