//! The keyboard side: what the watcher thread knows (`Rules`), and what it does with each key.
//! It keeps the last characters typed, and when they end with an abbreviation it holds the
//! last key back and tells the app, which deletes the abbreviation and types the text.
//!
//! With suggestions on (off by default), it also notices each sentence as it's finished
//! (Enter, Tab, `.`, `!` or `?`, a click, another window), and passes ones of three words or
//! more to the app, which only counts them, in memory. Never in excluded apps or Drawer's own.

use crate::events::{Pending, TypeEvent};
use crate::matcher::{Buffer, Entry, find_in};
use drawer_shell::Proxy;
use drawer_win::typing::{Typed, Watcher};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::HWND;

/// What the watcher matches against; the app replaces it when snippets or settings change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    pub entries: Vec<Entry>,
    /// Lowercase app file names where nothing expands.
    pub excluded: Vec<String>,
    /// Drawer's own file name (lowercase). In its windows (the Snippets window's Try it box)
    /// every snippet expands, whatever app its group is limited to.
    pub own_app: String,
    /// Notice finished sentences for suggestions (Settings).
    pub suggest: bool,
}

/// The longest sentence kept for suggestions; one longer isn't a phrase to make a snippet of.
const PHRASE_MAX: usize = 200;

/// Whether a finished sentence is worth counting: three words or more, mostly letters.
pub fn worth_counting(phrase: &str) -> bool {
    let n = phrase.chars().count();
    (20..=PHRASE_MAX).contains(&n) && phrase.split_whitespace().count() >= 3 && phrase.chars().filter(|c| c.is_alphabetic()).count() * 2 >= n
}

/// The watcher's own state, on its thread: what was typed, the app in front, and how many
/// keys came as characters and as resets (for the log; never which keys).
pub struct KeyState {
    buffer: Buffer,
    window: isize,
    app: String,
    pub chars: u32,
    pub resets: u32,
    /// The sentence being typed (suggestions only).
    phrase: String,
    /// A sentence just finished, worth counting.
    finished: Option<String>,
    /// An abbreviation expanded in this sentence, so it isn't one typed out.
    expanded: bool,
}

impl KeyState {
    pub fn new() -> KeyState {
        KeyState { buffer: Buffer::default(), window: 0, app: String::new(), chars: 0, resets: 0, phrase: String::new(), finished: None, expanded: false }
    }

    /// The app keys last went to (lowercase file name).
    pub fn app(&self) -> &str {
        &self.app
    }

    /// A sentence finished since the last call, for suggestions.
    pub fn take_phrase(&mut self) -> Option<String> {
        self.finished.take()
    }

    fn finish_phrase(&mut self, rules: &Rules) {
        let phrase = std::mem::take(&mut self.phrase);
        let phrase = phrase.trim();
        if rules.suggest && !std::mem::take(&mut self.expanded) && worth_counting(phrase) {
            self.finished = Some(phrase.to_string());
        }
    }

    /// Handles one key in `window` (whose app is `app_of(window)`, asked when it changes).
    /// `Some` means hold the key back and expand.
    pub fn key(&mut self, typed: Typed, window: isize, rules: &Rules, app_of: impl Fn(isize) -> String) -> Option<Pending> {
        let (ch, vk) = match typed {
            Typed::Reset => {
                self.resets += 1;
                self.buffer.clear();
                self.finish_phrase(rules);
                return None;
            }
            Typed::Backspace => {
                self.buffer.pop();
                self.phrase.pop();
                return None;
            }
            Typed::Char { ch, vk } => (ch, vk),
        };
        self.chars += 1;
        self.buffer.push(ch);
        if self.window != window {
            self.finish_phrase(rules);
            self.window = window;
            self.app = app_of(window).to_lowercase();
        }
        if rules.excluded.contains(&self.app) {
            self.phrase.clear();
            return None;
        }
        let any_app = !rules.own_app.is_empty() && self.app == rules.own_app;
        if rules.suggest && !any_app {
            match ch {
                '\n' | '\t' => self.finish_phrase(rules),
                '.' | '!' | '?' => {
                    self.phrase.push(ch);
                    self.finish_phrase(rules);
                }
                _ if self.phrase.chars().count() > PHRASE_MAX => self.phrase.clear(),
                _ => self.phrase.push(ch),
            }
        }
        let found = find_in(&rules.entries, self.buffer.as_str(), (!any_app).then_some(self.app.as_str()))?;
        self.buffer.clear();
        // An abbreviation was typed: this sentence isn't one typed out.
        self.expanded = true;
        self.phrase.clear();
        Some(Pending { found, held: Some((ch, vk)), window })
    }
}

impl Default for KeyState {
    fn default() -> Self {
        KeyState::new()
    }
}

/// Starts watching the keyboard with `rules`; found abbreviations go to `proxy`.
pub fn start(rules: Arc<Mutex<Rules>>, proxy: Proxy<TypeEvent>) -> Result<Watcher, String> {
    let mut state = KeyState::new();
    let mut announced = String::new();
    drawer_win::typing::watch(move |typed, window| {
        // Never wait on the app: a key that comes while the rules are being replaced just passes.
        let Ok(rules) = rules.try_lock() else { return false };
        let app_of = |w: isize| drawer_win::input::process_name(HWND(w as *mut _)).unwrap_or_default();
        let found = state.key(typed, window, &rules, app_of);
        if let Some(phrase) = state.take_phrase() {
            let _ = proxy.send_event(TypeEvent::Phrase(phrase));
        }
        // For the log: which app, and how many keys, every so often. Never which keys.
        if state.app() != announced || state.chars >= 40 {
            announced = state.app().to_string();
            let _ = proxy.send_event(TypeEvent::TypingIn { app: announced.clone(), chars: state.chars, resets: state.resets });
            (state.chars, state.resets) = (0, 0);
        }
        match found {
            Some(pending) => proxy.send_event(TypeEvent::Expand(pending)).is_ok(),
            None => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Expand;

    fn rules() -> Rules {
        Rules {
            entries: vec![Entry { snippet: 7, abbreviation: "btw".into(), expand: Expand::AfterSeparator, only_in: Vec::new(), pattern: None }],
            excluded: vec!["keepass.exe".into()],
            own_app: "drawer.exe".into(),
            suggest: false,
        }
    }

    fn type_into(state: &mut KeyState, text: &str, window: isize, app: &str) -> Option<Pending> {
        let mut last = None;
        for ch in text.chars() {
            let typed = match ch {
                '\u{8}' => Typed::Backspace,
                '\u{0}' => Typed::Reset,
                _ => Typed::Char { ch, vk: 0 },
            };
            last = state.key(typed, window, &rules(), |_| app.to_string());
        }
        last
    }

    #[test]
    fn an_abbreviation_is_found_with_the_key_to_hold_back() {
        let mut s = KeyState::new();
        let p = type_into(&mut s, "so btw ", 1, "notepad.exe").unwrap();
        assert_eq!((p.found.snippet, p.held.map(|h| h.0), p.window), (7, Some(' '), 1));
        assert_eq!(type_into(&mut s, "x", 1, "notepad.exe"), None, "the buffer starts over after a match");
    }

    #[test]
    fn in_drawers_own_windows_a_snippet_limited_to_another_app_expands() {
        let mut r = rules();
        r.entries[0].only_in = vec!["telegram.exe".into()];
        let mut s = KeyState::new();
        let mut typed = |app: &str| "btw ".chars().filter_map(|ch| s.key(Typed::Char { ch, vk: 0 }, app.len() as isize, &r, |_| app.to_string())).last();
        assert!(typed("notepad.exe").is_none(), "limited to Telegram");
        assert!(typed("Telegram.exe").is_some());
        assert!(typed("Drawer.exe").is_some(), "the Try it box tries every snippet");
    }

    #[test]
    fn backspace_resets_and_other_windows_are_followed() {
        let mut s = KeyState::new();
        assert!(type_into(&mut s, "btx\u{8}w ", 1, "notepad.exe").is_some(), "a typo fixed with Backspace");
        assert!(type_into(&mut s, "bt\u{0}w ", 1, "notepad.exe").is_none(), "a click in between");
        assert!(type_into(&mut s, "btw ", 2, "KeePass.exe").is_none(), "an excluded app");
        assert!(type_into(&mut s, "btw ", 3, "notepad.exe").is_some());
    }

    #[test]
    fn finished_sentences_are_noticed_only_with_suggestions_on() {
        let mut r = rules();
        let mut s = KeyState::new();
        let phrases = |s: &mut KeyState, r: &Rules, text: &str, app: &str| {
            let mut out = Vec::new();
            for ch in text.chars() {
                let typed = match ch {
                    '\u{8}' => Typed::Backspace,
                    '\u{1}' => Typed::Reset,
                    _ => Typed::Char { ch, vk: 0 },
                };
                s.key(typed, app.bytes().map(isize::from).sum(), r, |_| app.to_string());
                out.extend(s.take_phrase());
            }
            out
        };
        assert!(phrases(&mut s, &r, "Submitted for processing today.\n", "notepad.exe").is_empty(), "off by default");
        r.suggest = true;
        assert_eq!(phrases(&mut s, &r, "Submitted for processx\u{8}ing today.", "notepad.exe"), ["Submitted for processing today."]);
        assert_eq!(phrases(&mut s, &r, "Please send the video\n", "notepad.exe"), ["Please send the video"], "Enter ends one");
        assert_eq!(phrases(&mut s, &r, "one more sentence here\u{1}", "notepad.exe"), ["one more sentence here"], "a click ends one");
        assert!(phrases(&mut s, &r, "too short.", "notepad.exe").is_empty());
        assert!(phrases(&mut s, &r, "my secret vault phrase here.", "keepass.exe").is_empty(), "excluded apps");
        assert!(phrases(&mut s, &r, "typed in the try it box.", "drawer.exe").is_empty(), "Drawer's own windows");
        assert!(phrases(&mut s, &r, "so btw this was an abbreviation.", "notepad.exe").is_empty(), "a sentence with an abbreviation isn't counted");
        assert!(!worth_counting("1234 5678 9012 3456 7890") && worth_counting("Thanks for your order"));
    }
}
