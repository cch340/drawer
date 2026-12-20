//! Finding clips: what the user types in the popup's search box.
//!
//! Words are matched against a clip's text and its app (all must match), as typed, ranked
//! higher at the start of a word. With [`Query::fuzzy`] (Settings › Clipmark › Fuzzy search, off
//! by default) a word's letters in order match too, below matches as typed (`gtcm` finds
//! "git commit"). Filters narrow the list first:
//! - `is:pinned`
//! - `type:text|image|file|link|email|color|path`
//! - `app:<name>`, matching the start of the app's file name (`app:code` → Code.exe)

use crate::model::{Clip, Kind};

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Query {
    pub words: Vec<String>,
    pub pinned_only: bool,
    /// A `type:` value (lowercase).
    pub kind: Option<String>,
    /// An `app:` value (lowercase).
    pub app: Option<String>,
    /// Words also match by their letters in order. Never typed: the popup sets it from Settings.
    pub fuzzy: bool,
}

impl Query {
    pub fn parse(text: &str) -> Query {
        let mut q = Query::default();
        for token in text.split_whitespace() {
            let lower = token.to_lowercase();
            if lower == "is:pinned" {
                q.pinned_only = true;
            } else if let Some(v) = lower.strip_prefix("type:").filter(|v| !v.is_empty()) {
                q.kind = Some(v.trim_end_matches('s').to_string()); // "files", "links" work too
            } else if let Some(v) = lower.strip_prefix("app:").filter(|v| !v.is_empty()) {
                q.app = Some(v.to_string());
            } else {
                q.words.push(lower);
            }
        }
        q
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty() && !self.pinned_only && self.kind.is_none() && self.app.is_none()
    }

    fn passes_filters(&self, clip: &Clip) -> bool {
        if self.pinned_only && !clip.pinned {
            return false;
        }
        if let Some(kind) = &self.kind {
            let ok = match kind.as_str() {
                "image" => clip.kind == Kind::Image,
                "file" => clip.kind == Kind::Files,
                "text" => clip.kind == Kind::Text,
                other => clip.kind == Kind::Text && clip.text_kind().filter_name() == other,
            };
            if !ok {
                return false;
            }
        }
        if let Some(app) = &self.app
            && !clip.source.to_lowercase().starts_with(app.as_str())
        {
            return false;
        }
        true
    }

    /// How well `clip` matches (higher is better), or `None` if it doesn't.
    pub fn score(&self, clip: &Clip) -> Option<i64> {
        if !self.passes_filters(clip) {
            return None;
        }
        // Long clips: matching the first part is enough, and keeps typing quick.
        let text: String = clip.text.chars().take(20_000).collect::<String>().to_lowercase();
        let source = clip.source.to_lowercase();
        let mut total = 0;
        for word in &self.words {
            let best = word_score(word, &text, self.fuzzy).max(word_score(word, &source, self.fuzzy).map(|s| s / 2));
            total += best?;
        }
        Some(total)
    }
}

/// `word` in `hay`: as-is (more at the start of a word, most at the very start), or failing
/// that, when `fuzzy`, its letters in order within a short stretch (see [`compact_span`]),
/// tighter first.
fn word_score(word: &str, hay: &str, fuzzy: bool) -> Option<i64> {
    if word.is_empty() {
        return Some(0);
    }
    if let Some(at) = hay.find(word) {
        let starts_word = at == 0 || !hay[..at].chars().next_back().is_some_and(char::is_alphanumeric);
        return Some(1000 + if at == 0 { 300 } else if starts_word { 200 } else { 0 } - (at.min(200) as i64));
    }
    if !fuzzy {
        return None;
    }
    let word: Vec<char> = word.chars().collect();
    let span = compact_span(&word, hay)?;
    Some(500 - (span - word.len()) as i64 * 10)
}

/// The shortest stretch of `hay` (in characters) holding `word`'s letters in order, if it's
/// at most three times the word's length plus two. Without that limit a short word would
/// match nearly any long clip, its letters scattered over pages.
fn compact_span(word: &[char], hay: &str) -> Option<usize> {
    let limit = word.len() * 3 + 2;
    let hay: Vec<char> = hay.chars().collect();
    let mut best: Option<usize> = None;
    for start in (0..hay.len()).filter(|&i| hay[i] == word[0]) {
        // Greedy from this start, giving up once the stretch is too long.
        let mut at = start;
        let mut matched = true;
        for &wc in &word[1..] {
            match (at + 1..hay.len().min(start + limit)).find(|&i| hay[i] == wc) {
                Some(i) => at = i,
                None => {
                    matched = false;
                    break;
                }
            }
        }
        if matched {
            let span = at - start + 1;
            best = Some(best.map_or(span, |b: usize| b.min(span)));
            if span == word.len() {
                break;
            }
        }
    }
    best
}

/// The indices of `clips` that match, best first. With no words, the list keeps its order
/// (pinned first, then most recent) and only filters apply.
pub fn search(clips: &[Clip], query: &Query) -> Vec<usize> {
    let mut hits: Vec<(usize, i64)> = clips.iter().enumerate().filter_map(|(i, c)| query.score(c).map(|s| (i, s))).collect();
    if !query.words.is_empty() {
        // Stable: equal scores keep the list's order.
        hits.sort_by_key(|&(_, score)| std::cmp::Reverse(score));
    }
    hits.into_iter().map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    fn clip(id: i64, kind: Kind, text: &str, source: &str, pinned: bool) -> Clip {
        Clip { id, kind, text: text.into(), width: 0, height: 0, source: source.into(), created: 0, used: 0, uses: 0, pinned, formatted: false, collection: None, position: 0 }
    }

    /// What a search finds with Fuzzy search on.
    fn texts(clips: &[Clip], q: &str) -> Vec<String> {
        search(clips, &Query { fuzzy: true, ..Query::parse(q) }).into_iter().map(|i| clips[i].text.clone()).collect()
    }

    /// What a search finds with Fuzzy search off (the default).
    fn texts_as_typed(clips: &[Clip], q: &str) -> Vec<String> {
        search(clips, &Query::parse(q)).into_iter().map(|i| clips[i].text.clone()).collect()
    }

    #[test]
    fn parses_filters_and_words() {
        let q = Query::parse("  Is:Pinned type:Links app:Code hello WORLD ");
        assert_eq!(q, Query { words: vec!["hello".into(), "world".into()], pinned_only: true, kind: Some("link".into()), app: Some("code".into()), fuzzy: false });
        assert!(Query::parse("   ").is_empty());
        assert_eq!(Query::parse("type:").words, ["type:"], "an empty filter is a word");
    }

    #[test]
    fn exact_matches_beat_scattered_letters() {
        let clips = [
            clip(1, Kind::Text, "great commit message", "", false),
            clip(2, Kind::Text, "git commit -m", "", false),
            clip(3, Kind::Text, "nothing here", "", false),
        ];
        assert_eq!(texts(&clips, "git"), ["git commit -m"]);
        assert_eq!(texts(&clips, "gtcm"), ["git commit -m", "great commit message"], "letters in order, tighter first");
        assert_eq!(texts(&clips, "commit"), ["git commit -m", "great commit message"], "both at a word start: the earlier one first");
        let same = [clip(1, Kind::Text, "x one", "", false), clip(2, Kind::Text, "y one", "", false)];
        assert_eq!(texts(&same, "one"), ["x one", "y one"], "equal scores keep the list's order");
        assert!(texts(&clips, "xyz").is_empty());
    }

    #[test]
    fn scattered_letters_far_apart_dont_match() {
        assert_eq!(compact_span(&['g', 'i', 't'], "great commit message"), None, "g…i…t spans 12 letters");
        assert_eq!(compact_span(&['g', 't', 'c', 'm'], "git commit -m"), Some(7));
        assert_eq!(compact_span(&['a', 'b'], "a........ab"), Some(2), "the tightest stretch wins");
        let long = format!("t{}he", " ".repeat(5000));
        assert_eq!(word_score("the", &long, true), None);
    }

    #[test]
    fn without_fuzzy_only_words_as_typed_match() {
        let clips = [
            clip(1, Kind::Text, "git commit -m", "", false),
            clip(2, Kind::Text, "tx 0x9f3a2b7c", "", false),
            clip(3, Kind::Text, "Ünïcode Straße", "", false),
        ];
        assert!(texts_as_typed(&clips, "gcm").is_empty(), "letters in order don't match");
        assert!(texts_as_typed(&clips, "9327").is_empty(), "digits scattered in a hash don't match");
        assert_eq!(texts(&clips, "9327"), ["tx 0x9f3a2b7c"], "they do with fuzzy on");
        assert_eq!(texts_as_typed(&clips, "commit"), ["git commit -m"]);
        assert_eq!(texts_as_typed(&clips, "3a2b"), ["tx 0x9f3a2b7c"]);
        assert_eq!(texts_as_typed(&clips, "straße"), ["Ünïcode Straße"]);
        assert!(!Settings::default().fuzzy_search, "off by default, as on the Mac");
    }

    #[test]
    fn every_word_must_match() {
        let clips = [clip(1, Kind::Text, "alpha beta", "", false), clip(2, Kind::Text, "alpha", "", false)];
        assert_eq!(texts(&clips, "alpha beta"), ["alpha beta"]);
        assert_eq!(texts(&clips, "beta alpha"), ["alpha beta"], "in any order");
    }

    #[test]
    fn word_starts_rank_above_middles() {
        let clips = [clip(1, Kind::Text, "superset", "", false), clip(2, Kind::Text, "the set", "", false), clip(3, Kind::Text, "set up", "", false)];
        assert_eq!(texts(&clips, "set"), ["set up", "the set", "superset"]);
    }

    #[test]
    fn the_app_name_matches_too() {
        let clips = [clip(1, Kind::Text, "some text", "Code.exe", false), clip(2, Kind::Text, "other", "notepad.exe", false)];
        assert_eq!(texts(&clips, "code"), ["some text"]);
        assert_eq!(texts(&clips, "app:note"), ["other"]);
    }

    #[test]
    fn filters() {
        let clips = [
            clip(1, Kind::Text, "https://example.com", "", false),
            clip(2, Kind::Text, "#ff0000", "", true),
            clip(3, Kind::Image, "", "", false),
            clip(4, Kind::Files, "C:\\x.txt", "", false),
            clip(5, Kind::Text, "plain words", "", false),
        ];
        assert_eq!(search(&clips, &Query::parse("is:pinned")), [1]);
        assert_eq!(search(&clips, &Query::parse("type:link")), [0]);
        assert_eq!(search(&clips, &Query::parse("type:color")), [1]);
        assert_eq!(search(&clips, &Query::parse("type:image")), [2]);
        assert_eq!(search(&clips, &Query::parse("type:files")), [3]);
        assert_eq!(search(&clips, &Query::parse("type:text")), [0, 1, 4]);
        assert_eq!(search(&clips, &Query::parse("")), [0, 1, 2, 3, 4], "no query: everything, in order");
    }

    #[test]
    fn non_ascii_text_matches() {
        let clips = [clip(1, Kind::Text, "你好，世界", "", false), clip(2, Kind::Text, "Ünïcode Straße", "", false)];
        assert_eq!(texts(&clips, "世界"), ["你好，世界"]);
        assert_eq!(texts(&clips, "straße"), ["Ünïcode Straße"]);
        assert_eq!(texts(&clips, "üc"), ["Ünïcode Straße"]);
    }
}
