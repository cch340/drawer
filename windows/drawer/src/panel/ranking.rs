//! How well a name matches what's typed in Drawer's panel, and what comes first. Pure; how well
//! names match is in `shared/panel-cases.json`, for the Mac too.

pub use drawer_win::text::fold;
use std::collections::HashMap;

/// How well a name matches, best first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Match {
    /// The whole name.
    Whole,
    /// Its start.
    Start,
    /// The start of a word in it, for every word typed.
    Words,
    /// The first letters of its words (`vsc`, Visual Studio Code).
    Initials,
    /// Its other words.
    Also,
    /// A part of a word.
    Part,
}

struct Spelling {
    whole: String,
    words: Vec<String>,
    initials: [String; 2],
}

/// Something that can be found: its names, and other words that find it.
pub struct Name {
    names: Vec<Spelling>,
    also: Vec<String>,
}

/// The parts of a word written like TextEdit; 1Password's are "1" and "Password".
fn pieces(word: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut before = None;
    for (i, c) in word.char_indices() {
        if c.is_uppercase() && before.is_some_and(|b: char| !b.is_uppercase()) {
            parts.push(&word[start..i]);
            start = i;
        }
        before = Some(c);
    }
    parts.push(&word[start..]);
    parts
}

impl Name {
    pub fn new(names: &[&str], also: &str) -> Name {
        let spelling = |name: &&str| {
            let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
            let pieces: Vec<&str> = words.iter().flat_map(|w| pieces(w)).collect();
            let initials = |of: &[&str]| fold(&of.iter().filter_map(|w| w.chars().next()).collect::<String>());
            Spelling { whole: fold(name), initials: [initials(&words), initials(&pieces)], words: words.iter().chain(&pieces).map(|w| fold(w)).collect() }
        };
        Name { names: names.iter().map(spelling).collect(), also: also.split_whitespace().map(fold).collect() }
    }

    /// `None` when it doesn't match. `typed` as `fold` gives it.
    pub fn matches(&self, typed: &str) -> Option<Match> {
        let parts: Vec<&str> = typed.split_whitespace().collect();
        if parts.is_empty() {
            return None;
        }
        self.names.iter().filter_map(|name| self.spelled(&parts, name)).min()
    }

    fn spelled(&self, parts: &[&str], name: &Spelling) -> Option<Match> {
        let together = parts.join(" ");
        if name.whole == together {
            return Some(Match::Whole);
        }
        if name.whole.starts_with(&together) {
            return Some(Match::Start);
        }
        let starts = |part: &str, words: &[String]| words.iter().any(|w| w.starts_with(part));
        if parts.iter().all(|p| starts(p, &name.words)) {
            return Some(Match::Words);
        }
        if parts.len() == 1 && together.chars().count() > 1 && name.initials.iter().any(|i| i.starts_with(&together)) {
            return Some(Match::Initials);
        }
        let either = |part: &str| starts(part, &name.words) || starts(part, &self.also);
        if parts.iter().all(|p| either(p)) {
            return Some(Match::Also);
        }
        let inside = |part: &str| part.chars().count() > 2 && (name.whole.contains(part) || self.also.iter().any(|w| w.contains(part)));
        parts.iter().all(|p| either(p) || inside(p)).then_some(Match::Part)
    }
}

/// How many features and apps are listed at most.
pub const MOST: usize = 8;

/// One thing `best` chooses from.
pub struct Candidate<'a> {
    pub name: &'a Name,
    pub is_app: bool,
    /// How much it's used; 0 for never.
    pub used: f64,
}

/// Which of `things` `typed` finds, best first, by their place: how well it matches, then how
/// much each is used. Those never used take turns, a feature then an app, so that one kind
/// doesn't push the other out.
pub fn best<'a>(typed: &str, things: impl Iterator<Item = Candidate<'a>>) -> Vec<usize> {
    let typed = fold(typed);
    let mut turns: HashMap<(Match, bool), usize> = HashMap::new();
    let mut found: Vec<(Match, f64, usize, bool, usize)> = Vec::new();
    for (i, thing) in things.enumerate() {
        let Some(how) = thing.name.matches(&typed) else { continue };
        let mut turn = 0;
        if thing.used == 0.0 {
            let next = turns.entry((how, thing.is_app)).or_default();
            turn = *next;
            *next += 1;
        }
        found.push((how, thing.used, turn, thing.is_app, i));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3)));
    found.into_iter().take(MOST).map(|f| f.4).collect()
}
