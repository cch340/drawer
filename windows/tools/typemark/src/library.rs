//! The snippets, kept as plain JSON in `%APPDATA%\Typemark\snippets.json` so they're easy to
//! back up, read and sync. Snippets live in groups; a group can be switched off, or work only
//! in some apps.

use crate::settings::Expand;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Library {
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Group {
    pub id: u64,
    pub name: String,
    /// Off: none of its snippets expand.
    pub enabled: bool,
    /// Its snippets expand only in these apps (file names, `OUTLOOK.EXE`); empty: everywhere.
    pub only_in: Vec<String>,
    pub snippets: Vec<Snippet>,
}

impl Default for Group {
    fn default() -> Self {
        Group { id: 0, name: String::new(), enabled: true, only_in: Vec::new(), snippets: Vec::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Snippet {
    pub id: u64,
    /// What's typed (`;addr`). Lowercase letters match any case, and the text follows it:
    /// `;Addr` capitalizes, `;ADDR` types it in capitals. Empty: the snippet is only kept, to
    /// copy or to put in with the search.
    pub abbreviation: String,
    /// What it becomes, with variables (`{date}`, `{cursor}`… see `render`).
    pub text: String,
    /// When it expands; `None` follows Settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expand: Option<Expand>,
    /// The abbreviation is a pattern (a regular expression) for what was just typed, its
    /// groups typed with `{match:1}`. Patterns match as written (case counts unless `(?i)`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pattern: bool,
    /// The text is Markdown (**bold**, *italic*, [links](https://…), lists, headings), pasted
    /// as formatted text where the app takes it and as plain text elsewhere.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub formatted: bool,
}

/// Why a snippet won't expand, to show next to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    HasSpaces,
    /// Another snippet that's on has the same abbreviation (any case).
    Duplicate,
    /// A pattern that isn't a valid regular expression.
    BadPattern,
    /// A pattern that would match nothing typed at all.
    PatternMatchesNothing,
}

impl Problem {
    pub fn message(self) -> &'static str {
        match self {
            Problem::HasSpaces => "An abbreviation can't have spaces",
            Problem::Duplicate => "Another snippet has this abbreviation; only one of them expands",
            Problem::BadPattern => "This isn't a pattern Typemark can read (a regular expression)",
            Problem::PatternMatchesNothing => "This pattern would match even when nothing is typed",
        }
    }
}

impl Library {
    /// A first library: a few examples to show what snippets can do.
    pub fn starter() -> Library {
        let mut library = Library::default();
        let group = library.add_group("Examples");
        for (abbreviation, text) in [
            (";date", "{date}"),
            (";time", "{time}"),
            (";shrug", "¯\\_(ツ)_/¯"),
            (";thanks", "Thank you for your message. {cursor}\n\nBest regards,"),
            (";reply", "Hi {ask:Name},\n\nThanks for your order {ask:Order no}. It's {ask:Status=on its way|ready to collect|delayed}.\n\nBest regards,"),
        ] {
            let id = library.add_snippet(group);
            if let Some(s) = library.snippet_mut(id) {
                s.abbreviation = abbreviation.into();
                s.text = text.into();
            }
        }
        library
    }

    fn next_id(&self) -> u64 {
        let groups = self.groups.iter().map(|g| g.id);
        let snippets = self.groups.iter().flat_map(|g| g.snippets.iter().map(|s| s.id));
        groups.chain(snippets).max().unwrap_or(0) + 1
    }

    /// Adds an empty group; returns its id.
    pub fn add_group(&mut self, name: &str) -> u64 {
        let id = self.next_id();
        self.groups.push(Group { id, name: name.into(), ..Group::default() });
        id
    }

    /// Adds an empty snippet to `group` (to a new group when there's none); returns its id.
    pub fn add_snippet(&mut self, group: u64) -> u64 {
        if self.groups.is_empty() {
            self.add_group("Snippets");
        }
        let id = self.next_id();
        let index = self.groups.iter().position(|g| g.id == group).unwrap_or(0);
        self.groups[index].snippets.push(Snippet { id, ..Snippet::default() });
        id
    }

    pub fn group(&self, id: u64) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn group_mut(&mut self, id: u64) -> Option<&mut Group> {
        self.groups.iter_mut().find(|g| g.id == id)
    }

    pub fn snippet(&self, id: u64) -> Option<&Snippet> {
        self.groups.iter().flat_map(|g| &g.snippets).find(|s| s.id == id)
    }

    pub fn snippet_mut(&mut self, id: u64) -> Option<&mut Snippet> {
        self.groups.iter_mut().flat_map(|g| &mut g.snippets).find(|s| s.id == id)
    }

    /// The group a snippet is in.
    pub fn group_of(&self, snippet: u64) -> Option<u64> {
        self.groups.iter().find(|g| g.snippets.iter().any(|s| s.id == snippet)).map(|g| g.id)
    }

    pub fn delete_snippet(&mut self, id: u64) {
        for g in &mut self.groups {
            g.snippets.retain(|s| s.id != id);
        }
    }

    /// Deletes a group and its snippets.
    pub fn delete_group(&mut self, id: u64) {
        self.groups.retain(|g| g.id != id);
    }

    /// Moves a snippet to the end of another group.
    pub fn move_snippet(&mut self, id: u64, to: u64) {
        if self.group_of(id) == Some(to) || self.group(to).is_none() {
            return;
        }
        let Some(snippet) = self.snippet(id).cloned() else { return };
        self.delete_snippet(id);
        if let Some(g) = self.group_mut(to) {
            g.snippets.push(snippet);
        }
    }

    /// Every snippet, with its group.
    pub fn all(&self) -> impl Iterator<Item = (&Group, &Snippet)> {
        self.groups.iter().flat_map(|g| g.snippets.iter().map(move |s| (g, s)))
    }

    /// Why `id` won't expand, if it should: one without an abbreviation isn't meant to.
    pub fn problem(&self, id: u64) -> Option<Problem> {
        let s = self.snippet(id)?;
        let a = s.abbreviation.as_str();
        if a.is_empty() {
            return None;
        }
        if s.pattern {
            return match regex::Regex::new(a) {
                Err(_) => Some(Problem::BadPattern),
                Ok(re) if re.is_match("") => Some(Problem::PatternMatchesNothing),
                Ok(_) => None,
            };
        }
        if a.chars().any(char::is_whitespace) {
            return Some(Problem::HasSpaces);
        }
        let key = a.to_lowercase();
        let duplicate = self.all().any(|(g, other)| other.id != id && g.enabled && !other.pattern && other.abbreviation.to_lowercase() == key);
        duplicate.then_some(Problem::Duplicate)
    }

    /// The snippet with this abbreviation: exactly as written, or else in any case.
    pub fn by_abbreviation(&self, abbreviation: &str) -> Option<&Snippet> {
        let plain = || self.all().map(|(_, s)| s).filter(|s| !s.pattern && !s.abbreviation.is_empty());
        plain().find(|s| s.abbreviation == abbreviation).or_else(|| plain().find(|s| s.abbreviation.to_lowercase() == abbreviation.to_lowercase()))
    }

    /// A snippet's text with the snippets it puts in (`{snippet:…}`) written out.
    pub fn full_text(&self, snippet: &Snippet) -> String {
        crate::render::inline_snippets(&snippet.text, &|a| self.by_abbreviation(a).map(|s| s.text.clone()))
    }

    /// Missing file: the starter library. Unreadable file: renamed to `<name>.bad` (so nothing
    /// typed is lost), then an empty one.
    pub fn load(path: &Path) -> Library {
        let Ok(text) = std::fs::read_to_string(path) else { return Library::starter() };
        match serde_json::from_str(&text) {
            Ok(library) => library,
            Err(_) => {
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                Library::default()
            }
        }
    }

    /// Writes to a temporary file, then renames it over the real one.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }

    pub fn path(debug: bool) -> PathBuf {
        let appdata = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
        appdata.join("Typemark").join(if debug { "snippets-debug.json" } else { "snippets.json" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_are_added_moved_and_deleted_with_fresh_ids() {
        let mut lib = Library::default();
        let s = lib.add_snippet(99);
        assert_eq!(lib.groups.len(), 1, "a group is made for the first snippet");
        let first = lib.groups[0].id;
        let other = lib.add_group("Work");
        assert!(s != first && other != s && other != first);
        lib.move_snippet(s, other);
        assert_eq!(lib.group_of(s), Some(other));
        assert!(lib.group(first).unwrap().snippets.is_empty());
        lib.delete_group(other);
        assert!(lib.snippet(s).is_none(), "a group's snippets go with it");
        lib.delete_group(first);
        assert!(lib.groups.is_empty());
    }

    #[test]
    fn problems_are_found_and_duplicates_ignore_case_and_groups_that_are_off() {
        let mut lib = Library::default();
        let g = lib.add_group("A");
        let a = lib.add_snippet(g);
        let b = lib.add_snippet(g);
        assert_eq!(lib.problem(a), None, "no abbreviation: only kept");
        assert!(lib.by_abbreviation("").is_none());
        lib.snippet_mut(a).unwrap().abbreviation = "my addr".into();
        assert_eq!(lib.problem(a), Some(Problem::HasSpaces));
        lib.snippet_mut(a).unwrap().abbreviation = ";addr".into();
        lib.snippet_mut(b).unwrap().abbreviation = ";ADDR".into();
        assert_eq!(lib.problem(a), Some(Problem::Duplicate));
        let off = lib.add_group("Off");
        lib.move_snippet(b, off);
        lib.group_mut(off).unwrap().enabled = false;
        assert_eq!(lib.problem(a), None, "the other one is in a group that's off");
    }

    #[test]
    fn the_file_round_trips_and_a_bad_one_is_kept_aside() {
        let dir = std::env::temp_dir().join("typemark-tests").join(format!("library-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("snippets.json");
        let starter = Library::load(&path);
        assert_eq!(starter, Library::starter(), "no file: the examples");
        assert!(starter.all().all(|(_, s)| starter.problem(s.id).is_none()), "the examples all work");
        let mut lib = starter.clone();
        lib.snippet_mut(lib.groups[0].snippets[0].id).unwrap().expand = Some(Expand::Immediately);
        lib.save(&path).unwrap();
        assert_eq!(Library::load(&path), lib);
        let json = std::fs::read_to_string(&path).unwrap();
        assert!(json.contains("\"onlyIn\"") && json.contains("\"expand\": \"immediately\""), "{json}");
        std::fs::write(&path, "{ nope").unwrap();
        assert_eq!(Library::load(&path), Library::default());
        assert!(path.with_extension("json.bad").exists(), "what was typed isn't lost");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
