//! The debug harness, for checking Typemark without a person at the keyboard. It never watches
//! the keyboard, types into another app, or touches the real snippets or settings.
//!
//! - `--debug-snippets [--select ;thanks | suggestions | kept]` (`suggestions`: sample suggestions; `kept`: a
//!   sample snippet with emoji and no abbreviation) [--grab-to file.png] [--quit-after S]`: the Snippets
//!   window over the example snippets, at 120,120. Prints `WINDOW x,y,w,h "Typemark Snippets" …
//!   HWND n`; `--grab-to` saves an image of it and prints `GRABBED`.
//! - `--debug-expand "typed text" [--immediately]`: feeds the text to the matcher one character
//!   at a time, as the keyboard watcher would, over the example snippets, and prints each
//!   expansion (`EXPAND ;date -> 20/12/2026`) and the text as it would read afterwards.
//!   Blanks (`{ask:…}`) take their defaults, and the line says which it would ask for.
//! - `--debug-search [--grab-to file.png]`: the search popup over the example snippets. Prints
//!   `PICKED ;abbreviation` or `PICKED nothing` when it's answered; nothing is typed.
//! - `--debug-form ;reply [--grab-to file.png] [--quit-after S]`: the fill-in form for that
//!   example snippet, at 120,120. Prints `WINDOW …`, and `FORM ;reply {values}` or
//!   `FORM ;reply cancelled` when it's answered; nothing is typed.

use crate::app::App;
use crate::engine::{KeyState, Rules};
use crate::events::TypeEvent;
use crate::library::Library;
use crate::matcher::{apply_case, entries};
use crate::render::{Formats, render};
use crate::settings::{Expand, Settings};
use drawer_shell::PixelRect;
use drawer_win::typing::Typed;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use winit::event_loop::EventLoop;

pub fn run(args: &[String]) -> i32 {
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    drawer_win::exclude::set_show_in_captures(args.iter().any(|a| a == "--show-in-captures"));
    if let Some(text) = value("--debug-expand") {
        let expand = if args.iter().any(|a| a == "--immediately") { Expand::Immediately } else { Expand::AfterSeparator };
        println!("{}", expand_text(&text, &Library::starter(), expand, &Formats::from_windows()));
        return 0;
    }
    let quit_after = value("--quit-after").and_then(|s| s.parse::<f32>().ok()).unwrap_or(5.0);
    if args.iter().any(|a| a == "--debug-snippets") {
        return snippets(quit_after, Start::Snippets(value("--select")), value("--grab-to").map(PathBuf::from));
    }
    if args.iter().any(|a| a == "--debug-search") {
        return snippets(quit_after, Start::Search, value("--grab-to").map(PathBuf::from));
    }
    if let Some(abbreviation) = value("--debug-form") {
        return snippets(quit_after, Start::Form(abbreviation), value("--grab-to").map(PathBuf::from));
    }
    eprintln!("unknown debug flag; see typemark/src/debug.rs");
    2
}

/// What typing `text` would do: each expansion, then the text as it would read.
pub fn expand_text(text: &str, library: &Library, expand: Expand, formats: &Formats) -> String {
    let settings = Settings { expand, ..Settings::default() };
    let rules = Rules { entries: entries(library, &settings), excluded: Vec::new(), own_app: String::new(), suggest: false };
    let mut state = KeyState::new();
    let mut result = String::new();
    let mut report = String::new();
    for ch in text.chars() {
        let typed = if ch == '\u{8}' { Typed::Backspace } else { Typed::Char { ch, vk: 0 } };
        if typed == Typed::Backspace {
            result.pop();
        }
        let Some(pending) = state.key(typed, 1, &rules, |_| "notepad.exe".into()) else {
            if typed != Typed::Backspace {
                result.push(ch);
            }
            continue;
        };
        let snippet = library.snippet(pending.found.snippet).expect("found in the library");
        let text = library.full_text(snippet);
        let rendered = render(&text, &drawer_win::files::LocalTime::now(), formats, &mut || Some("(clipboard)".into()), &pending.found.capture_values());
        let asks: Vec<String> = crate::render::fields(&text).into_iter().map(|f| f.name).collect();
        let out = apply_case(&rendered.text, pending.found.case);
        // The abbreviation typed so far (without the held key) goes; the text comes.
        let delete = pending.found.chars - usize::from(pending.found.separator.is_none());
        for _ in 0..delete {
            result.pop();
        }
        result.push_str(&out);
        if let Some(sep) = pending.found.separator {
            result.push(sep);
        }
        let asks = if asks.is_empty() { String::new() } else { format!(", asks for {}", asks.join(", ")) };
        report.push_str(&format!("EXPAND {} -> {:?} (cursor back {}{asks})\n", snippet.abbreviation, out, rendered.cursor_back));
    }
    format!("{report}RESULT {result:?}")
}

/// What the harness opens.
enum Start {
    /// The Snippets window, with this snippet chosen.
    Snippets(Option<String>),
    /// The fill-in form for this snippet.
    Form(String),
    /// The search popup.
    Search,
}

fn snippets(quit_after: f32, start: Start, grab_to: Option<PathBuf>) -> i32 {
    let event_loop = match EventLoop::<TypeEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let dir = std::env::temp_dir().join("typemark-harness");
    let _ = std::fs::remove_dir_all(&dir);
    let proxy = drawer_shell::Proxy::new(event_loop.create_proxy());
    let start_select = if let Start::Snippets(s) = &start { s.clone() } else { None };
    let mut app = App::new(proxy, Default::default(), dir.join("settings.json"), dir.join("snippets.json"), false);
    let (_, scale) = drawer_win::input::work_area_at(120, 120);
    let rect = |(w, h): (f32, f32)| PixelRect { x: 120, y: 120, w: (w * scale).round() as u32, h: (h * scale).round() as u32 };
    match start {
        Start::Snippets(select) => app.open_at_start = Some((rect(crate::manager::SIZE), select)),
        Start::Form(abbreviation) => {
            let n = app.library().all().find(|(_, s)| s.abbreviation == abbreviation).map_or(0, |(_, s)| crate::render::fields(&s.text).len());
            app.form_at_start = Some((rect((crate::form::WIDTH, crate::form::estimated_height(n))), abbreviation));
        }
        Start::Search => app.search_at_start = Some(rect(crate::search::SIZE)),
    }
    if matches!(&start_select, Some(s) if s == "suggestions") {
        app.sample_suggestions();
    }
    if matches!(&start_select, Some(s) if s == "kept") {
        app.sample_kept();
    }
    app.report_window = true;
    app.grab_to = grab_to;
    app.quit_at = Some(Instant::now() + Duration::from_secs_f32(quit_after));
    match event_loop.run_app(&mut app) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formats() -> Formats {
        Formats { date: "yyyy".into(), time: "HH".into() }
    }

    #[test]
    fn typing_expands_the_examples_as_the_watcher_would() {
        let lib = Library::starter();
        let out = expand_text("hi ;shrug ok", &lib, Expand::AfterSeparator, &formats());
        assert!(out.ends_with(r#"RESULT "hi ¯\\_(ツ)_/¯ ok""#), "{out}");
        let out = expand_text("x;shrug", &lib, Expand::Immediately, &formats());
        assert!(out.ends_with(r#"RESULT "x¯\\_(ツ)_/¯""#), "{out}");
        let out = expand_text(";SHRUG.", &lib, Expand::AfterSeparator, &formats());
        assert!(out.contains("EXPAND ;shrug"), "any case: {out}");
        let out = expand_text(";thx\u{8}anks ", &lib, Expand::AfterSeparator, &formats());
        assert!(out.contains("cursor back"), "a typo fixed with Backspace: {out}");
    }
}
