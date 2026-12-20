//! Finding an abbreviation at the end of what was just typed. Pure: the keyboard watcher feeds
//! it characters (`Buffer`), and it says which snippet, if any, to expand.

use crate::library::Library;
use crate::settings::{Expand, Settings};

/// The last characters typed, as far as they're known (a reset clears them).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Buffer(String);

impl Buffer {
    /// Enough for any abbreviation and the character before it.
    const MAX: usize = 64;

    pub fn push(&mut self, ch: char) {
        self.0.push(ch);
        let extra = self.0.chars().count().saturating_sub(Self::MAX);
        if extra > 0 {
            let cut = self.0.char_indices().nth(extra).map_or(0, |(i, _)| i);
            self.0.drain(..cut);
        }
    }

    pub fn pop(&mut self) {
        self.0.pop();
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One snippet the watcher can expand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub snippet: u64,
    pub abbreviation: String,
    pub expand: Expand,
    /// Lowercase app file names it's limited to; empty: everywhere.
    pub only_in: Vec<String>,
    /// For a pattern snippet: the pattern, anchored at the end of what was typed.
    pub pattern: Option<Pattern>,
}

/// A compiled pattern (compared by what it was compiled from).
#[derive(Clone, Debug)]
pub struct Pattern(pub regex::Regex);

impl PartialEq for Pattern {
    fn eq(&self, other: &Pattern) -> bool {
        self.0.as_str() == other.0.as_str()
    }
}

impl Eq for Pattern {}

impl Pattern {
    /// `source` anchored at the end; `None` if it isn't valid or would match nothing typed.
    pub fn new(source: &str) -> Option<Pattern> {
        let re = regex::Regex::new(&format!("(?:{source})$")).ok()?;
        (!re.is_match("")).then_some(Pattern(re))
    }

    /// Where it matches at the end of `text`: the characters matched, and what each group
    /// caught.
    fn at_end(&self, text: &str) -> Option<(usize, usize, Vec<String>)> {
        let caps = self.0.captures(text)?;
        let whole = caps.get(0)?;
        let captures = caps.iter().map(|c| c.map_or(String::new(), |m| m.as_str().to_string())).collect();
        Some((whole.start(), whole.as_str().chars().count(), captures))
    }
}

/// The snippets that can expand: in groups that are on, with an abbreviation that works. When
/// two have the same one, the first wins.
pub fn entries(library: &Library, settings: &Settings) -> Vec<Entry> {
    let mut seen = std::collections::HashSet::new();
    library
        .all()
        .filter(|(g, s)| g.enabled && !s.abbreviation.is_empty())
        .filter_map(|(g, s)| {
            let pattern = if s.pattern {
                Some(Pattern::new(&s.abbreviation)?)
            } else if s.abbreviation.chars().any(char::is_whitespace) || !seen.insert(s.abbreviation.to_lowercase()) {
                return None;
            } else {
                None
            };
            Some(Entry {
                snippet: s.id,
                abbreviation: s.abbreviation.clone(),
                expand: s.expand.unwrap_or(settings.expand),
                only_in: g.only_in.iter().map(|a| a.to_lowercase()).collect(),
                pattern,
            })
        })
        .collect()
}

/// How the typed abbreviation's capitals carry over to the text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Case {
    AsIs,
    /// `;Addr`: the text starts with a capital.
    Capitalize,
    /// `;ADDR`: the text in capitals.
    Upper,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Match {
    pub snippet: u64,
    /// Characters of the abbreviation typed (to delete).
    pub chars: usize,
    /// The space, Enter or punctuation that ended it (`AfterSeparator`); typed again after the text.
    pub separator: Option<char>,
    pub case: Case,
    /// What a pattern's groups caught (0 is all of it); empty for a plain abbreviation.
    pub captures: Vec<String>,
}

impl Match {
    /// The values `render` takes for what a pattern caught (`{match:1}`).
    pub fn capture_values(&self) -> std::collections::HashMap<String, String> {
        self.captures.iter().enumerate().map(|(i, c)| (crate::render::match_key(i), c.clone())).collect()
    }
}

/// What ends a word: white space and punctuation.
pub fn is_separator(ch: char) -> bool {
    ch.is_whitespace() || ch.is_ascii_punctuation()
}

/// The snippet whose abbreviation `buffer` (ending with the key just typed) completes, in
/// `app`. The longest abbreviation wins.
pub fn find(entries: &[Entry], buffer: &str, app: &str) -> Option<Match> {
    find_in(entries, buffer, Some(app))
}

/// [`find`], where `None` means any app: every snippet that's on, whatever app its group is
/// limited to (the Snippets window's Try it box).
pub fn find_in(entries: &[Entry], buffer: &str, app: Option<&str>) -> Option<Match> {
    let app = app.map(str::to_lowercase);
    let last = buffer.chars().last()?;
    let before_last = &buffer[..buffer.len() - last.len_utf8()];
    entries
        .iter()
        .filter(|e| e.only_in.is_empty() || app.as_ref().is_none_or(|a| e.only_in.contains(a)))
        .filter_map(|e| {
            if let Some(pattern) = &e.pattern {
                return match e.expand {
                    Expand::Immediately => {
                        let (_, chars, captures) = pattern.at_end(buffer)?;
                        Some(Match { snippet: e.snippet, chars, separator: None, case: Case::AsIs, captures })
                    }
                    Expand::AfterSeparator => {
                        if !is_separator(last) {
                            return None;
                        }
                        let (start, chars, captures) = pattern.at_end(before_last)?;
                        // Starting a word, like a plain abbreviation.
                        if before_last[..start].chars().last().is_some_and(|c| !is_separator(c)) {
                            return None;
                        }
                        Some(Match { snippet: e.snippet, chars, separator: Some(last), case: Case::AsIs, captures })
                    }
                };
            }
            let n = e.abbreviation.chars().count();
            match e.expand {
                Expand::Immediately => {
                    let case = ends_with(buffer, &e.abbreviation)?;
                    Some(Match { snippet: e.snippet, chars: n, separator: None, case, captures: Vec::new() })
                }
                Expand::AfterSeparator => {
                    if !is_separator(last) {
                        return None;
                    }
                    let case = ends_with(before_last, &e.abbreviation)?;
                    // A whole word: nothing but a separator (or nothing known) before it.
                    let start = before_last.char_indices().rev().nth(n - 1).map_or(0, |(i, _)| i);
                    if before_last[..start].chars().last().is_some_and(|c| !is_separator(c)) {
                        return None;
                    }
                    Some(Match { snippet: e.snippet, chars: n, separator: Some(last), case, captures: Vec::new() })
                }
            }
        })
        .max_by_key(|m| m.chars)
}

/// Whether `text` ends with `abbreviation`, and how its capitals were typed. An abbreviation
/// with capitals must be typed exactly; an all-lowercase one matches any case.
fn ends_with(text: &str, abbreviation: &str) -> Option<Case> {
    let n = abbreviation.chars().count();
    if text.chars().count() < n {
        return None;
    }
    let start = text.char_indices().rev().nth(n - 1).map_or(0, |(i, _)| i);
    let typed = &text[start..];
    if abbreviation.chars().any(char::is_uppercase) {
        return (typed == abbreviation).then_some(Case::AsIs);
    }
    if !typed.chars().flat_map(char::to_lowercase).eq(abbreviation.chars()) {
        return None;
    }
    let letters: Vec<char> = typed.chars().filter(|c| c.is_alphabetic()).collect();
    Some(if letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase()) {
        Case::Upper
    } else if letters.first().is_some_and(|c| c.is_uppercase()) {
        Case::Capitalize
    } else {
        Case::AsIs
    })
}

/// The text with the typed abbreviation's capitals.
pub fn apply_case(text: &str, case: Case) -> String {
    match case {
        Case::AsIs => text.to_string(),
        Case::Upper => text.to_uppercase(),
        Case::Capitalize => {
            let mut out = String::with_capacity(text.len());
            let mut done = false;
            for ch in text.chars() {
                if !done && ch.is_alphabetic() {
                    out.extend(ch.to_uppercase());
                    done = true;
                } else {
                    out.push(ch);
                }
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64, abbreviation: &str, expand: Expand) -> Entry {
        Entry { snippet: id, abbreviation: abbreviation.into(), expand, only_in: Vec::new(), pattern: None }
    }

    fn typed(entries: &[Entry], text: &str) -> Option<Match> {
        find(entries, text, "notepad.exe")
    }

    #[test]
    fn after_a_separator_a_whole_word_expands_and_the_separator_is_kept() {
        let e = [entry(1, "btw", Expand::AfterSeparator)];
        assert_eq!(typed(&e, "btw"), None, "not yet");
        assert_eq!(typed(&e, "btw "), Some(Match { snippet: 1, chars: 3, separator: Some(' '), case: Case::AsIs, captures: Vec::new() }));
        assert_eq!(typed(&e, "ok btw,").map(|m| m.separator), Some(Some(',')));
        assert_eq!(typed(&e, "x\nbtw\n").map(|m| m.separator), Some(Some('\n')));
        assert_eq!(typed(&e, "abtw "), None, "part of another word");
        assert_eq!(typed(&e, "(btw)").map(|m| m.chars), Some(3), "after punctuation");
    }

    #[test]
    fn right_away_expands_on_the_last_character() {
        let e = [entry(2, ";sig", Expand::Immediately)];
        assert_eq!(typed(&e, "hello ;si"), None);
        assert_eq!(typed(&e, "hello ;sig"), Some(Match { snippet: 2, chars: 4, separator: None, case: Case::AsIs, captures: Vec::new() }));
        assert_eq!(typed(&e, "x;sig").map(|m| m.snippet), Some(2), "anywhere, like Beeftext");
    }

    #[test]
    fn capitals_carry_over_unless_the_abbreviation_has_its_own() {
        let e = [entry(1, "addr", Expand::AfterSeparator), entry(2, "ID", Expand::AfterSeparator)];
        assert_eq!(typed(&e, "Addr ").map(|m| m.case), Some(Case::Capitalize));
        assert_eq!(typed(&e, "ADDR ").map(|m| m.case), Some(Case::Upper));
        assert_eq!(typed(&e, "ID ").map(|m| m.snippet), Some(2));
        assert_eq!(typed(&e, "id "), None, "an abbreviation with capitals is typed exactly");
        assert_eq!(apply_case("hello world", Case::Capitalize), "Hello world");
        assert_eq!(apply_case("{x} ok", Case::Capitalize), "{X} ok", "the first letter, wherever it is");
        assert_eq!(apply_case("ok", Case::Upper), "OK");
    }

    #[test]
    fn the_longest_abbreviation_wins_and_apps_limit_a_group() {
        let mut e = vec![entry(1, "sig", Expand::Immediately), entry(2, ";sig", Expand::Immediately)];
        assert_eq!(typed(&e, ";sig").map(|m| m.snippet), Some(2));
        e[1].only_in = vec!["outlook.exe".into()];
        assert_eq!(typed(&e, ";sig").map(|m| m.snippet), Some(1), "the longer one is only for Outlook");
        assert_eq!(find(&e, ";sig", "OUTLOOK.EXE").map(|m| m.snippet), Some(2));
        assert_eq!(find_in(&e, ";sig", None).map(|m| m.snippet), Some(2), "any app: limits don't count");
    }

    #[test]
    fn unicode_abbreviations_and_a_buffer_that_forgets_old_characters() {
        let e = [entry(1, "→é", Expand::Immediately)];
        assert_eq!(typed(&e, "a→é").map(|m| m.chars), Some(2));
        let mut b = Buffer::default();
        for _ in 0..100 {
            b.push('é');
        }
        assert_eq!(b.as_str().chars().count(), 64);
        b.pop();
        b.push('x');
        assert!(b.as_str().ends_with("éx"));
        b.clear();
        assert_eq!(b.as_str(), "");
        assert_eq!(typed(&e, ""), None);
    }

    #[test]
    fn groups_that_are_off_and_broken_abbreviations_are_left_out() {
        let mut lib = Library::default();
        let g = lib.add_group("A");
        for a in ["ok", "", "has space", "OK"] {
            let id = lib.add_snippet(g);
            lib.snippet_mut(id).unwrap().abbreviation = a.into();
        }
        let list = entries(&lib, &Settings::default());
        assert_eq!(list.iter().map(|e| e.abbreviation.as_str()).collect::<Vec<_>>(), ["ok"], "empty, spaced and duplicate ones are out");
        assert_eq!(list[0].expand, Expand::AfterSeparator, "follows Settings");
        lib.group_mut(g).unwrap().enabled = false;
        assert!(entries(&lib, &Settings::default()).is_empty());
    }

    #[test]
    fn patterns_match_the_end_and_pass_on_their_groups() {
        let pattern = |source: &str, expand| Entry { pattern: Pattern::new(source), ..entry(9, source, expand) };
        let e = [pattern(r"#(\d+)", Expand::AfterSeparator), entry(1, "btw", Expand::AfterSeparator)];
        let m = typed(&e, "see #123 ").expect("matches");
        assert_eq!((m.snippet, m.chars, m.separator), (9, 4, Some(' ')));
        assert_eq!(m.captures, ["#123", "123"]);
        assert_eq!(m.capture_values().get("match:1").map(String::as_str), Some("123"));
        assert_eq!(typed(&e, "x#123 "), None, "starting a word");
        assert_eq!(typed(&e, "#12a "), None, "up to the separator");
        let now = [pattern(r"(?i):d(\d)", Expand::Immediately)];
        assert_eq!(typed(&now, "x:D4").map(|m| (m.chars, m.captures)), Some((3, vec![":D4".into(), "4".into()])), "right away, inside a word too");
        assert!(Pattern::new("(").is_none() && Pattern::new("a*").is_none(), "invalid, or matching nothing typed");
    }
}
