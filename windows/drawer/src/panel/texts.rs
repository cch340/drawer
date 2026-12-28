//! The person's snippets and clips, ready for Drawer's panel to search: each only while its switch
//! in Settings is on. Made in the background each time the panel opens, and gone when it closes.

use super::ranking::{Match, Name, fold};
use crate::events::ShellEvent;
use clipmark::model::{Clip, Kind};
use drawer_shell::Proxy;
use std::sync::{Arc, Mutex};
use typemark::library::Library;

/// How many snippets, and how many clips, are listed at most. Both have a window with all of them.
pub const MOST: usize = 3;
/// How much of a clip is searched, in characters.
const LONGEST: usize = 20_000;

/// A snippet the panel can put in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelSnippet {
    pub id: u64,
    /// May be empty: the snippet is only kept to be found.
    pub abbreviation: String,
    /// Its text on one line, variables as they're written.
    pub text: String,
}

/// A clip the panel can paste.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelClip {
    pub id: i64,
    pub glyph: char,
    /// The line of it that has what was typed.
    pub line: String,
}

/// Text that's searched with every letter typed: `fold`ed already.
struct Searchable(String);

impl Searchable {
    /// `Words` when each of `words` starts a word in it, `Part` when one is only inside a word, which
    /// takes three letters, as for names.
    fn matches(&self, words: &[&str]) -> Option<Match> {
        let mut how = Match::Words;
        for word in words {
            match place(&self.0, word)? {
                (_, true) => {}
                _ if word.chars().count() > 2 => how = Match::Part,
                _ => return None,
            }
        }
        Some(how)
    }
}

/// Where `word` is in `text`, both `fold`ed, and whether it starts a word there: the first place
/// where it does, or else the first of all.
fn place(text: &str, word: &str) -> Option<(usize, bool)> {
    let first = word.chars().next()?;
    let mut inside = None;
    let mut from = 0;
    while let Some(at) = text[from..].find(word).map(|i| i + from) {
        // Chinese and Japanese have no spaces between words, so any place in them will do.
        if !first.is_ascii() || !text[..at].ends_with(|c: char| c.is_ascii_alphanumeric()) {
            return Some((at, true));
        }
        inside = inside.or(Some((at, false)));
        from = at + first.len_utf8();
    }
    inside
}

#[derive(Default)]
pub struct PanelTexts {
    snippets: Vec<(PanelSnippet, Name, Searchable)>,
    clips: Vec<(i64, char, String, Searchable)>,
}

/// What the texts are made of, copied so that it can be done in the background.
pub struct Sources {
    snippets: Vec<(String, u64, String, String)>,
    clips: Vec<(i64, char, String)>,
}

impl Sources {
    /// `clips`: in the history's order, the pinned ones first and then the newest.
    pub fn new(snippets: Option<&Library>, clips: Option<&[Clip]>) -> Sources {
        let usable = snippets.into_iter().flat_map(Library::all).filter(|(group, s)| group.enabled && !s.pattern && !s.text.trim().is_empty());
        let clip = |clip: &Clip| {
            // Files by name: their paths have the same folders in them. And not by the app a clip came
            // from, as the history does: "chrome" would list whatever was copied there last.
            let text = match clip.kind {
                Kind::Files => clip.files().iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy()).collect::<Vec<_>>().join("\n"),
                _ => clip.text.chars().take(LONGEST).collect(),
            };
            (!text.is_empty()).then(|| (clip.id, clipmark::popup::glyph_for(clip), text))
        };
        Sources {
            snippets: usable.map(|(group, s)| (group.name.clone(), s.id, s.abbreviation.clone(), s.text.clone())).collect(),
            clips: clips.unwrap_or_default().iter().filter_map(clip).collect(),
        }
    }

    pub fn prepare(self) -> PanelTexts {
        let snippet = |(group, id, abbreviation, text): (String, u64, String, String)| {
            let line = text.lines().filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
            let searchable = Searchable(fold(&format!("{abbreviation} {text} {group}")));
            let name = Name::new(&[&abbreviation], "");
            (PanelSnippet { id, abbreviation, text: line }, name, searchable)
        };
        PanelTexts {
            snippets: self.snippets.into_iter().map(snippet).collect(),
            clips: self.clips.into_iter().map(|(id, glyph, text)| (id, glyph, Searchable(fold(&text)), text)).map(|(id, glyph, s, text)| (id, glyph, text, s)).collect(),
        }
    }
}

impl PanelTexts {
    /// The snippets that `typed` finds: by the abbreviation, then by the text or the group's name.
    pub fn snippets(&self, typed: &str) -> Vec<PanelSnippet> {
        let typed = fold(typed);
        let words: Vec<&str> = typed.split_whitespace().collect();
        if words.is_empty() {
            return Vec::new();
        }
        let how = |(i, (_, name, text)): (usize, &(PanelSnippet, Name, Searchable))| match name.matches(&typed) {
            Some(how) => Some((false, how, i)),
            None => text.matches(&words).map(|how| (true, how, i)),
        };
        let mut found: Vec<(bool, Match, usize)> = self.snippets.iter().enumerate().filter_map(how).collect();
        found.sort();
        found.into_iter().take(MOST).map(|(_, _, i)| self.snippets[i].0.clone()).collect()
    }

    /// The clips that `typed` finds, in the history's order: words that start with it first.
    pub fn clips(&self, typed: &str) -> Vec<PanelClip> {
        let typed = fold(typed);
        let words: Vec<&str> = typed.split_whitespace().collect();
        let Some(first) = words.first() else { return Vec::new() };
        let (mut starting, mut inside) = (Vec::new(), Vec::new());
        for clip in &self.clips {
            match clip.3.matches(&words) {
                Some(Match::Words) => starting.push(clip),
                Some(_) if inside.len() < MOST => inside.push(clip),
                _ => {}
            }
            if starting.len() == MOST {
                break;
            }
        }
        starting.into_iter().chain(inside).take(MOST).map(|(id, glyph, text, _)| PanelClip { id: *id, glyph: *glyph, line: line_with(text, first) }).collect()
    }
}

/// The line of `text` that has `word` (`fold`ed), where it starts one if it does, and from shortly
/// before it when it's far along.
fn line_with(text: &str, word: &str) -> String {
    use clipmark::model::one_line;
    const WIDEST: usize = 160;
    let mut found: Option<(&str, String, usize)> = None;
    for line in text.lines() {
        let plain = fold(line);
        if let Some((at, starts)) = place(&plain, word)
            && (starts || found.is_none())
        {
            found = Some((line, plain, at));
            if starts {
                break;
            }
        }
    }
    let Some((line, plain, at)) = found else { return one_line(text, WIDEST) };
    let before = plain[..at].chars().count();
    if before <= 50 {
        return one_line(line, WIDEST);
    }
    // Nearly always letter for letter; a few that `fold` makes two of don't matter here.
    let near: Vec<char> = line.chars().skip(before - 24).collect();
    let start = near[..24.min(near.len())].iter().position(|c| c.is_whitespace()).unwrap_or(0);
    format!("…{}", one_line(&near[start..].iter().collect::<String>(), WIDEST))
}

/// The texts of the panel that's open.
#[derive(Default)]
pub struct TextList {
    now: Arc<Mutex<Arc<PanelTexts>>>,
}

impl TextList {
    /// The same `Arc` until they change.
    pub fn now(&self) -> Arc<PanelTexts> {
        self.now.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Makes them in the background.
    pub fn prepare(&mut self, sources: Sources, proxy: Proxy<ShellEvent>) {
        self.clear();
        if sources.snippets.is_empty() && sources.clips.is_empty() {
            return;
        }
        let now = Arc::downgrade(&self.now);
        std::thread::spawn(move || {
            let texts = Arc::new(sources.prepare());
            // Unless the panel closed meanwhile.
            if let Some(now) = now.upgrade() {
                *now.lock().unwrap_or_else(|e| e.into_inner()) = texts;
                let _ = proxy.send_event(ShellEvent::PanelChanged);
            }
        });
    }

    pub fn clear(&mut self) {
        self.now = Default::default();
    }

    #[cfg(test)]
    pub fn set(&mut self, texts: PanelTexts) {
        self.now = Arc::new(Mutex::new(Arc::new(texts)));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn library() -> Library {
        let mut library = Library::default();
        let work = library.add_group("Work");
        let add = |library: &mut Library, group, abbreviation: &str, text: &str| {
            let id = library.add_snippet(group);
            let s = library.snippet_mut(id).unwrap();
            (s.abbreviation, s.text) = (abbreviation.into(), text.into());
            id
        };
        add(&mut library, work, ";sig", "Best regards,\nThe reply team");
        add(&mut library, work, ";reply", "Hi {ask:Name},\nthanks for writing.");
        add(&mut library, work, "", "Kept without an abbreviation");
        let pattern = add(&mut library, work, r"rep(\d+)", "a pattern");
        library.snippet_mut(pattern).unwrap().pattern = true;
        add(&mut library, work, ";report", "");
        let off = library.add_group("Off");
        add(&mut library, off, ";replace", "of a group that's off");
        library.groups.iter_mut().find(|g| g.id == off).unwrap().enabled = false;
        library
    }

    pub fn clip(id: i64, text: &str) -> Clip {
        Clip { id, kind: Kind::Text, text: text.into(), width: 0, height: 0, source: "chrome.exe".into(), created: 0, used: 0, uses: 0, pinned: false, formatted: false, collection: None, position: 0 }
    }

    #[test]
    fn snippets_by_abbreviation_then_text() {
        let texts = Sources::new(Some(&library()), None).prepare();
        let find = |typed: &str| -> Vec<String> { texts.snippets(typed).into_iter().map(|s| if s.abbreviation.is_empty() { s.text } else { s.abbreviation }).collect() };
        assert_eq!(find("re"), [";reply", ";sig"], "the abbreviation before the text; no pattern, none that's empty or off");
        assert_eq!(find(";re"), [";reply"]);
        assert_eq!(find("THANKS hi"), [";reply"], "every word, in any order");
        assert_eq!(find("eply"), [";reply", ";sig"], "a part of a word, from three letters");
        assert!(find("ep").is_empty() && find("  ").is_empty());
        assert_eq!(find("kept"), ["Kept without an abbreviation"]);
        assert_eq!(find("work").len(), MOST, "its group finds it, three at most");
        assert_eq!(texts.snippets(";sig")[0].text, "Best regards, The reply team");
    }

    #[test]
    fn clips_in_the_historys_order() {
        let long = "word ".repeat(30) + "needle after it";
        let of = |id, kind, text: &str| Clip { kind, ..clip(id, text) };
        let history = [
            clip(1, "ssh deploy@build-07.example.net"),
            clip(2, "Zürich, 3 March"),
            of(3, Kind::Files, "C:\\Users\\me\\Documents\\Q4 report.pdf\nC:\\Users\\me\\Documents\\Q4 data.numbers"),
            of(4, Kind::Image, ""),
            of(5, Kind::Image, "Acme Ltd\t1,200"),
            clip(6, "First line\n  the invoice is on this one\nlast"),
            clip(7, "会议在微信里"),
            clip(8, &long),
            clip(9, "reinvoiced"),
            clip(10, "Invoice 2"),
            clip(11, "invoice 3"),
            clip(12, "invoice 4"),
        ];
        let texts = Sources::new(None, Some(&history)).prepare();
        let find = |typed: &str| -> Vec<i64> { texts.clips(typed).iter().map(|c| c.id).collect() };
        let line = |typed: &str| texts.clips(typed)[0].line.clone();
        assert_eq!(find("deploy"), [1]);
        assert_eq!(find("zurich"), [2], "without its accent");
        assert_eq!(find("report"), [3], "a file by its name");
        assert!(find("documents").is_empty(), "not by its folder");
        assert!(find("chrome").is_empty(), "nor a clip by the app it's from");
        assert_eq!(find("acme"), [5], "a table row's picture by its text");
        assert_eq!(find("微信"), [7]);
        assert_eq!(find("invoice"), [6, 10, 11], "newest first, three at most, a word's start before its middle");
        assert_eq!(find("reinv"), [9]);
        assert_eq!(find("voice"), [6, 9, 10], "a part of a word, from three letters");
        assert!(find("ce").is_empty() && find(" ").is_empty());
        assert_eq!(line("invoice"), "the invoice is on this one", "shows the line that has it");
        assert_eq!(line("needle"), "…word word word word needle after it", "from near it in a long line");
        assert_eq!((line("acme"), line("data")), ("Acme Ltd · 1,200".into(), "Q4 data.numbers".into()));
    }

    #[test]
    fn a_long_history_is_searched_quickly() {
        let history: Vec<Clip> = (0..2000).map(|i| clip(i, &format!("{i} {}", "some words of an ordinary clip ".repeat(30)))).collect();
        let texts = Sources::new(None, Some(&history)).prepare();
        let start = std::time::Instant::now();
        assert!(texts.clips("nowhere in there").is_empty());
        // About 5 ms; the limit is far off, for busy build machines.
        assert!(start.elapsed().as_millis() < 500, "{:?}", start.elapsed());
    }
}
