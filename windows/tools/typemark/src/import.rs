//! Bringing snippets in from other text expanders, and sending them out as CSV.
//!
//! - **Beeftext:** its `comboList.json` (in `%LOCALAPPDATA%\beeftext.org\Beeftext`). Its
//!   groups come along; its variables become Typemark's: `#{clipboard}`, `#{date}`,
//!   `#{time}`, `#{dateTime:dd/MM/yyyy}`, `#{cursor}`, `#{combo:kw}` (another snippet) and
//!   `#{input:Question}` (a blank). Others are kept as text.
//! - **Espanso:** a match file (`.yml`): `trigger`/`triggers` with `replace` or `form`,
//!   `$|$` (the cursor), and `{{vars}}` of the clipboard, date and form kinds.
//! - **CSV:** abbreviation, text and (optionally) group, one snippet a row; a first row of
//!   column names is skipped. Export writes the same columns.

use crate::library::Library;
use crate::settings::Expand;
use std::collections::HashMap;

/// Snippets found in a file, by group.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub groups: Vec<FoundGroup>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoundGroup {
    pub name: String,
    pub enabled: bool,
    /// Abbreviation, text (Typemark's), and when it expands.
    pub snippets: Vec<(String, String, Option<Expand>)>,
}

impl Found {
    pub fn count(&self) -> usize {
        self.groups.iter().map(|g| g.snippets.len()).sum()
    }
}

/// What an import did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub added: usize,
    /// Left out: already in the library (see [`identity`]), or empty.
    pub skipped: usize,
}

/// What makes a snippet the same as another: its abbreviation in any case or, without one, its
/// text. `None` when it has neither.
pub fn identity(abbreviation: &str, text: &str) -> Option<(String, String)> {
    let abbreviation = abbreviation.trim();
    if !abbreviation.is_empty() {
        Some((abbreviation.to_lowercase(), String::new()))
    } else {
        (!text.trim().is_empty()).then(|| (String::new(), text.to_string()))
    }
}

impl Library {
    /// Adds what was found, each group into a group of the same name (made if needed, named
    /// after `source` when it has none).
    pub fn import(&mut self, found: Found, source: &str) -> Imported {
        let mut result = Imported::default();
        let mut taken: std::collections::HashSet<_> = self.all().filter_map(|(_, s)| identity(&s.abbreviation, &s.text)).collect();
        for group in found.groups {
            let name = if group.name.trim().is_empty() { source.to_string() } else { group.name.trim().to_string() };
            let mut target = self.groups.iter().find(|g| g.name == name).map(|g| g.id);
            for (abbreviation, text, expand) in group.snippets {
                let abbreviation = abbreviation.trim().to_string();
                if !identity(&abbreviation, &text).is_some_and(|i| taken.insert(i)) {
                    result.skipped += 1;
                    continue;
                }
                let g = *target.get_or_insert_with(|| {
                    let id = self.add_group(&name);
                    if let Some(made) = self.group_mut(id) {
                        made.enabled = group.enabled;
                    }
                    id
                });
                let id = self.add_snippet(g);
                if let Some(s) = self.snippet_mut(id) {
                    s.abbreviation = abbreviation;
                    s.text = text;
                    s.expand = expand;
                }
                result.added += 1;
            }
        }
        result
    }
}

impl Library {
    /// The library to add another Drawer's snippets to: the untouched examples a new Typemark
    /// starts with make way for them; anything else stays.
    pub fn to_import_into(&self) -> Library {
        if *self == Library::starter() { Library::default() } else { self.clone() }
    }

    /// Adds `other`'s snippets (another Drawer's `snippets.json`), each into the group of the
    /// same name, made with the other's settings if needed. One that's already here (see
    /// [`identity`]), or empty, is left out. A group's apps from a Mac have no `.exe`: it's added.
    pub fn merge(&mut self, other: &Library) -> Imported {
        let mut result = Imported::default();
        let mut taken: std::collections::HashSet<_> = self.all().filter_map(|(_, s)| identity(&s.abbreviation, &s.text)).collect();
        for group in &other.groups {
            let name = if group.name.trim().is_empty() { "Imported".to_string() } else { group.name.trim().to_string() };
            let mut target = self.groups.iter().find(|g| g.name == name).map(|g| g.id);
            for snippet in &group.snippets {
                let abbreviation = snippet.abbreviation.trim().to_string();
                if !identity(&abbreviation, &snippet.text).is_some_and(|i| taken.insert(i)) {
                    result.skipped += 1;
                    continue;
                }
                let g = *target.get_or_insert_with(|| {
                    let id = self.add_group(&name);
                    if let Some(made) = self.group_mut(id) {
                        made.enabled = group.enabled;
                        made.only_in = group.only_in.iter().map(|app| windows_app_name(app)).collect();
                    }
                    id
                });
                let id = self.add_snippet(g);
                if let Some(s) = self.snippet_mut(id) {
                    s.abbreviation = abbreviation;
                    s.text = snippet.text.clone();
                    s.expand = snippet.expand;
                    s.pattern = snippet.pattern;
                    s.formatted = snippet.formatted;
                }
                result.added += 1;
            }
        }
        result
    }
}

/// An app as Windows names it, by its file: `Slack` (from a Mac) becomes `Slack.exe`.
pub fn windows_app_name(app: &str) -> String {
    let app = app.trim();
    if app.to_ascii_lowercase().ends_with(".exe") { app.to_string() } else { format!("{app}.exe") }
}

/// Braces typed as they are in Typemark.
fn escape(text: &str) -> String {
    text.replace('{', "{{").replace('}', "}}")
}

// ---- Beeftext ----

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct BeefFile {
    #[serde(default)]
    combos: Vec<BeefCombo>,
    #[serde(default)]
    groups: Vec<BeefGroup>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct BeefCombo {
    #[serde(default)]
    keyword: String,
    #[serde(default)]
    snippet: String,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    group: String,
    /// 0 as in Beeftext's settings, 1 strict (right away), 2 loose (on a shortcut).
    #[serde(default)]
    matching_mode: i64,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct BeefGroup {
    #[serde(default)]
    uuid: String,
    #[serde(default)]
    name: String,
    #[serde(default = "yes")]
    enabled: bool,
}

fn yes() -> bool {
    true
}

/// Where Beeftext keeps its snippets, if it's there.
pub fn beeftext_file() -> Option<std::path::PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let path = std::path::Path::new(&local).join("beeftext.org").join("Beeftext").join("comboList.json");
    path.is_file().then_some(path)
}

/// Beeftext's `comboList.json`. A snippet that's off in Beeftext comes in a group that's off
/// ("<group> (off in Beeftext)").
pub fn beeftext(json: &str) -> Result<Found, String> {
    let file: BeefFile = serde_json::from_str(json).map_err(|e| format!("This isn't a Beeftext file ({e})"))?;
    let group_of: HashMap<&str, &BeefGroup> = file.groups.iter().map(|g| (g.uuid.as_str(), g)).collect();
    let mut found = Found::default();
    for combo in &file.combos {
        let group = group_of.get(combo.group.as_str());
        let base = group.map_or("Beeftext", |g| if g.name.trim().is_empty() { "Beeftext" } else { g.name.as_str() });
        let on = combo.enabled && group.is_none_or(|g| g.enabled);
        let name = if on { base.to_string() } else { format!("{base} (off in Beeftext)") };
        let index = match found.groups.iter().position(|g| g.name == name) {
            Some(i) => i,
            None => {
                found.groups.push(FoundGroup { name, enabled: on, snippets: Vec::new() });
                found.groups.len() - 1
            }
        };
        let expand = (combo.matching_mode == 1).then_some(Expand::Immediately);
        found.groups[index].snippets.push((combo.keyword.clone(), from_beeftext(&combo.snippet), expand));
    }
    Ok(found)
}

/// A Beeftext snippet in Typemark's words.
pub fn from_beeftext(snippet: &str) -> String {
    let mut out = String::new();
    let mut rest = snippet;
    while let Some(i) = rest.find("#{") {
        out.push_str(&escape(&rest[..i]));
        let tail = &rest[i + 2..];
        let Some(end) = tail.find('}') else {
            out.push_str(&escape(&rest[i..]));
            return out;
        };
        let inside = &tail[..end];
        let (name, arg) = inside.split_once(':').map_or((inside, None), |(n, a)| (n, Some(a)));
        let converted = match (name.trim(), arg) {
            ("clipboard", None) => Some("{clipboard}".to_string()),
            ("date", None) => Some("{date}".to_string()),
            ("time", None) => Some("{time}".to_string()),
            ("dateTime" | "datetime", None) => Some("{date} {time}".to_string()),
            ("dateTime" | "datetime", Some(format)) => Some(format!("{{date:{}}}", qt_format(format))),
            ("cursor", None) => Some("{cursor}".to_string()),
            ("combo" | "upper" | "lower" | "trim", Some(keyword)) => Some(format!("{{snippet:{}}}", keyword.trim())),
            ("input", Some(question)) if !question.trim().is_empty() => Some(format!("{{ask:{}}}", question.trim().replace(['=', '|'], " "))),
            _ => None,
        };
        out.push_str(&converted.unwrap_or_else(|| escape(&rest[i..i + 2 + end + 1])));
        rest = &tail[end + 1..];
    }
    out.push_str(&escape(rest));
    out
}

/// A Qt date format (Beeftext's) in Windows' letters: `hh` is 24-hour unless there's an AM/PM.
fn qt_format(format: &str) -> String {
    let twelve = format.contains("AP") || format.contains("ap") || format.contains('A') || format.contains('a');
    let mut out = String::new();
    let chars: Vec<char> = format.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            let end = chars[i + 1..].iter().position(|x| *x == '\'').map_or(chars.len(), |p| i + 1 + p);
            out.extend(&chars[i..(end + 1).min(chars.len())]);
            i = end + 1;
            continue;
        }
        let run = chars[i..].iter().take_while(|x| **x == c).count();
        match c {
            'h' if !twelve => out.push_str(&"H".repeat(run)),
            'A' | 'a' => {
                out.push_str("tt");
                // `AP` is one token.
                if chars.get(i + run).is_some_and(|n| n.eq_ignore_ascii_case(&'p')) {
                    i += 1;
                }
            }
            'z' => {}
            _ => out.extend(std::iter::repeat_n(c, run)),
        }
        i += run;
    }
    out.trim_end_matches(['.', ' ']).to_string()
}

// ---- Espanso ----

/// An Espanso match file: its `matches:` list.
pub fn espanso(yaml: &str) -> Result<Found, String> {
    let items = yaml_items(yaml);
    if items.is_empty() {
        return Err("No Espanso matches were found in this file".into());
    }
    let mut group = FoundGroup { name: "Espanso".into(), enabled: true, snippets: Vec::new() };
    for item in items {
        let triggers: Vec<String> = match item.get("trigger") {
            Some(Value::Text(t)) => vec![t.clone()],
            _ => match item.get("triggers") {
                Some(Value::List(list)) => list.clone(),
                _ => Vec::new(),
            },
        };
        let vars: HashMap<String, (String, String)> = item.vars.iter().map(|(n, k, f)| (n.clone(), (k.clone(), f.clone()))).collect();
        let text = match (item.get("replace"), item.get("form")) {
            (Some(Value::Text(t)), _) => from_espanso(t, &vars),
            (_, Some(Value::Text(form))) => from_espanso_form(form),
            _ => continue,
        };
        for trigger in triggers {
            group.snippets.push((trigger, text.clone(), None));
        }
    }
    Ok(Found { groups: vec![group] })
}

/// An Espanso `replace` in Typemark's words. `vars`: name → (type, date format).
fn from_espanso(replace: &str, vars: &HashMap<String, (String, String)>) -> String {
    let mut out = String::new();
    let mut rest = replace;
    loop {
        let cursor = rest.find("$|$");
        let var = rest.find("{{");
        let next = match (cursor, var) {
            (Some(c), Some(v)) => c.min(v),
            (Some(c), None) => c,
            (None, Some(v)) => v,
            (None, None) => break,
        };
        out.push_str(&escape(&rest[..next]));
        if cursor == Some(next) {
            out.push_str("{cursor}");
            rest = &rest[next + 3..];
            continue;
        }
        let tail = &rest[next + 2..];
        let Some(end) = tail.find("}}") else {
            out.push_str(&escape(&rest[next..]));
            return out;
        };
        let name = tail[..end].trim();
        let converted = if let Some((_, field)) = name.split_once('.') {
            Some(format!("{{ask:{field}}}"))
        } else {
            match vars.get(name).map(|(k, f)| (k.as_str(), f.as_str())) {
                Some(("clipboard", _)) => Some("{clipboard}".into()),
                Some(("date", "")) => Some("{date}".into()),
                Some(("date", format)) => Some(format!("{{date:{}}}", strftime_format(format))),
                _ => None,
            }
        };
        out.push_str(&converted.unwrap_or_else(|| escape(&rest[next..next + 2 + end + 2])));
        rest = &tail[end + 2..];
    }
    out.push_str(&escape(rest));
    out
}

/// An Espanso `form` (`Hi [[name]]`) in Typemark's words.
fn from_espanso_form(form: &str) -> String {
    let mut out = String::new();
    let mut rest = form;
    while let Some(i) = rest.find("[[") {
        let Some(end) = rest[i..].find("]]") else { break };
        out.push_str(&escape(&rest[..i]));
        out.push_str(&format!("{{ask:{}}}", rest[i + 2..i + end].trim()));
        rest = &rest[i + end + 2..];
    }
    out.push_str(&escape(rest));
    out
}

/// A strftime format (Espanso's dates) in Windows' letters.
fn strftime_format(format: &str) -> String {
    let mut out = String::new();
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            if c.is_ascii_alphabetic() {
                out.push_str(&format!("'{c}'"));
            } else {
                out.push(c);
            }
            continue;
        }
        out.push_str(match chars.next() {
            Some('d') => "dd",
            Some('e') => "d",
            Some('m') => "MM",
            Some('b') | Some('h') => "MMM",
            Some('B') => "MMMM",
            Some('y') => "yy",
            Some('Y') => "yyyy",
            Some('H') => "HH",
            Some('I') => "hh",
            Some('M') => "mm",
            Some('S') => "ss",
            Some('p') => "tt",
            Some('a') => "ddd",
            Some('A') => "dddd",
            Some('%') => "%",
            _ => "",
        });
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Value {
    Text(String),
    List(Vec<String>),
}

/// One `- ` item of `matches:`: its keys, and its `vars` (name, type, date format).
#[derive(Default, Debug)]
struct Item {
    keys: Vec<(String, Value)>,
    vars: Vec<(String, String, String)>,
}

impl Item {
    fn get(&self, key: &str) -> Option<&Value> {
        self.keys.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// A YAML scalar written on one line: quoted (with its escapes) or plain.
fn scalar(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(inner) = raw.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        let mut out = String::new();
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {}
            }
        }
        return out;
    }
    if let Some(inner) = raw.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    // A comment after a plain value.
    raw.split(" #").next().unwrap_or("").trim().to_string()
}

/// The items under `matches:`, read line by line: enough YAML for Espanso's match files
/// (plain, quoted and block values, inline and block lists, and `vars`).
fn yaml_items(yaml: &str) -> Vec<Item> {
    let lines: Vec<&str> = yaml.lines().collect();
    let mut items = Vec::new();
    let mut i = 0;
    let mut in_matches = false;
    let mut item_indent = 0;
    let mut current: Option<Item> = None;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            i += 1;
            continue;
        }
        if indent(line) == 0 {
            in_matches = t == "matches:";
            if let Some(item) = current.take() {
                items.push(item);
            }
            i += 1;
            continue;
        }
        if !in_matches {
            i += 1;
            continue;
        }
        let mut body = t;
        let mut key_indent = indent(line);
        if let Some(rest) = t.strip_prefix("- ")
            && (current.is_none() || indent(line) <= item_indent)
        {
            if let Some(item) = current.take() {
                items.push(item);
            }
            item_indent = indent(line);
            current = Some(Item::default());
            body = rest.trim();
            key_indent = item_indent + 2;
        }
        let Some(item) = current.as_mut() else {
            i += 1;
            continue;
        };
        let Some((key, value)) = body.split_once(':') else {
            i += 1;
            continue;
        };
        let (key, value) = (key.trim().to_string(), value.trim());
        i += 1;
        if key == "vars" {
            // Each var: `- name: x`, `type: date`, `params:` with `format: "%d"`.
            let mut var: Option<(String, String, String)> = None;
            while i < lines.len() && (lines[i].trim().is_empty() || indent(lines[i]) > key_indent || lines[i].trim_start().starts_with("- ") && indent(lines[i]) == key_indent) {
                let mut l = lines[i].trim();
                if let Some(rest) = l.strip_prefix("- ") {
                    // A new var starts.
                    if let Some(v) = var.replace(Default::default()) {
                        item.vars.push(v);
                    }
                    l = rest;
                }
                if let (Some(v), Some((k, val))) = (var.as_mut(), l.split_once(':')) {
                    match k.trim() {
                        "name" => v.0 = scalar(val),
                        "type" => v.1 = scalar(val),
                        "format" => v.2 = scalar(val),
                        _ => {}
                    }
                }
                i += 1;
            }
            if let Some(v) = var {
                item.vars.push(v);
            }
            continue;
        }
        let parsed = if value.starts_with('|') || value.starts_with('>') {
            let folded = value.starts_with('>');
            let keep_last = !value.contains('-');
            let mut block: Vec<&str> = Vec::new();
            while i < lines.len() && (lines[i].trim().is_empty() || indent(lines[i]) > key_indent) {
                block.push(lines[i]);
                i += 1;
            }
            while block.last().is_some_and(|l| l.trim().is_empty()) {
                block.pop();
            }
            let common = block.iter().filter(|l| !l.trim().is_empty()).map(|l| indent(l)).min().unwrap_or(0);
            let body: Vec<&str> = block.iter().map(|l| l.get(common..).unwrap_or("")).collect();
            let mut text = if folded { body.join(" ") } else { body.join("\n") };
            if keep_last {
                text.push('\n');
            }
            Value::Text(text)
        } else if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            Value::List(inner.split(',').map(scalar).filter(|s| !s.is_empty()).collect())
        } else if value.is_empty() {
            let mut list = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with("- ") && indent(lines[i]) > item_indent {
                list.push(scalar(&lines[i].trim_start()[2..]));
                i += 1;
            }
            Value::List(list)
        } else {
            Value::Text(scalar(value))
        };
        item.keys.push((key, parsed));
    }
    if let Some(item) = current {
        items.push(item);
    }
    items
}

// ---- CSV ----

/// Rows of a CSV file (quotes and doubled quotes understood).
fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            ('"', true) => quoted = false,
            ('"', false) if cell.is_empty() => quoted = true,
            (',', false) => row.push(std::mem::take(&mut cell)),
            ('\r', false) => {}
            ('\n', false) => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    rows
}

/// A CSV file: abbreviation, text, and optionally group. Text in braces is kept as written
/// (it's Typemark's own, as Export writes it).
pub fn csv(text: &str) -> Result<Found, String> {
    let mut rows = csv_rows(text);
    if rows.first().is_some_and(|r| r.first().is_some_and(|c| ["abbreviation", "keyword", "trigger", "shortcut", "abbr"].contains(&c.trim().to_lowercase().as_str()))) {
        rows.remove(0);
    }
    if rows.iter().any(|r| r.len() < 2) {
        return Err("Each row needs an abbreviation and its text, separated by a comma".into());
    }
    let mut found = Found::default();
    for row in rows {
        let group = row.get(2).map(|g| g.trim().to_string()).unwrap_or_default();
        let index = match found.groups.iter().position(|g| g.name == group) {
            Some(i) => i,
            None => {
                found.groups.push(FoundGroup { name: group, enabled: true, snippets: Vec::new() });
                found.groups.len() - 1
            }
        };
        found.groups[index].snippets.push((row[0].clone(), row[1].clone(), None));
    }
    Ok(found)
}

/// Every snippet as CSV: abbreviation, text, group.
pub fn to_csv(library: &Library) -> String {
    let cell = |s: &str| if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
    let mut out = String::from("abbreviation,text,group\r\n");
    for (g, s) in library.all() {
        out.push_str(&format!("{},{},{}\r\n", cell(&s.abbreviation), cell(&s.text), cell(&g.name)));
    }
    out
}

/// What kind of file `path` is, read and turned into snippets.
pub fn read_file(path: &std::path::Path) -> Result<(Found, &'static str), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("Couldn't read the file: {e}"))?;
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "json" => beeftext(&text).map(|f| (f, "Beeftext")),
        "yml" | "yaml" => espanso(&text).map(|f| (f, "Espanso")),
        "csv" | "txt" => csv(&text).map(|f| (f, "Imported")),
        _ => Err("Choose a Beeftext .json, an Espanso .yml or a .csv file".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_drawers_snippets_merge_in() {
        let mut other = Library::default();
        let work = other.add_group("Work");
        other.group_mut(work).unwrap().only_in = vec!["Slack".into(), "OUTLOOK.EXE".into()];
        for (a, t) in [(";date", "theirs"), (";new", "**new**")] {
            let id = other.add_snippet(work);
            let s = other.snippet_mut(id).unwrap();
            s.abbreviation = a.into();
            s.text = t.into();
            s.formatted = t.starts_with("**");
            s.expand = Some(Expand::Immediately);
        }
        let mut fresh = Library::starter().to_import_into();
        assert_eq!(fresh.merge(&other), Imported { added: 2, skipped: 0 });
        assert_eq!(fresh.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Work"], "the untouched examples make way");
        assert_eq!(fresh.groups[0].only_in, ["Slack.exe", "OUTLOOK.EXE"], "Mac app names get .exe");
        let new = fresh.by_abbreviation(";new").unwrap();
        assert!(new.formatted && new.expand == Some(Expand::Immediately), "each snippet's options come along");

        let mut mine = Library::starter();
        mine.add_group("Mine");
        let mut here = mine.to_import_into();
        assert_eq!(here.merge(&other), Imported { added: 1, skipped: 1 }, "a used abbreviation is left out");
        assert_eq!(here.by_abbreviation(";date").unwrap().text, "{date}", "the one here stays");
    }

    #[test]
    fn snippets_without_an_abbreviation_come_in_once() {
        let mut other = Library::default();
        let g = other.add_group("Forms");
        for text in ["🔵 Claim form", "Another", "Another", ""] {
            let id = other.add_snippet(g);
            other.snippet_mut(id).unwrap().text = text.into();
        }
        let mut here = Library::default();
        assert_eq!(here.merge(&other), Imported { added: 2, skipped: 2 }, "the same text again, and an empty one, are left out");
        assert_eq!(here.merge(&other), Imported { added: 0, skipped: 4 });
        let mut from_csv = Library::default();
        assert_eq!(from_csv.import(csv(&to_csv(&here)).unwrap(), "Imported"), Imported { added: 2, skipped: 0 });
        assert_eq!(from_csv.all().map(|(g, s)| (g.name.as_str(), s.text.as_str())).collect::<Vec<_>>(), [("Forms", "🔵 Claim form"), ("Forms", "Another")]);
    }

    #[test]
    fn beeftext_combos_and_variables_come_in() {
        let json = r##"{ "combos": [
            { "keyword": "sfp", "snippet": "Submitted {ok} #{dateTime:dd/MM/yyyy hh:mm} #{clipboard}#{cursor}", "enabled": true, "group": "{g1}", "matchingMode": 1 },
            { "keyword": "sig", "snippet": "#{input:Your name} #{combo:sfp} #{envVar:X} #{key:enter} #{dateTime:h:mm AP}", "enabled": false, "group": "{g1}", "matchingMode": 0 },
            { "keyword": "x", "snippet": "no group" }
        ], "groups": [ { "uuid": "{g1}", "name": "Telegram", "enabled": true } ], "fileFormatVersion": 8 }"##;
        let found = beeftext(json).unwrap();
        let names: Vec<_> = found.groups.iter().map(|g| (g.name.as_str(), g.enabled)).collect();
        assert_eq!(names, [("Telegram", true), ("Telegram (off in Beeftext)", false), ("Beeftext", true)]);
        assert_eq!(found.groups[0].snippets[0], ("sfp".into(), "Submitted {{ok}} {date:dd/MM/yyyy HH:mm} {clipboard}{cursor}".into(), Some(Expand::Immediately)));
        assert_eq!(found.groups[1].snippets[0].1, "{ask:Your name} {snippet:sfp} #{{envVar:X}} #{{key:enter}} {date:h:mm tt}");
        assert!(beeftext("[1, 2]").is_err());
    }

    #[test]
    fn the_users_beeftext_file_reads_if_there_is_one() {
        // Reads only; nothing is changed.
        if let Some(path) = beeftext_file() {
            let found = read_file(&path).expect("Beeftext's own file reads");
            assert!(found.0.count() > 0);
        }
    }

    #[test]
    fn espanso_matches_come_in() {
        let yaml = r##"
# comment
matches:
  - trigger: ":hi"
    replace: "Hello {there}$|$\n"
  - triggers: [":a", ':b']
    replace: |
      Line one
        indented
      Line two
  - trigger: ":date"
    replace: "Today is {{mydate}} and {{clip}}"
    vars:
      - name: mydate
        type: date
        params:
          format: "%d/%m/%Y at %H:%M"
      - name: clip
        type: clipboard
  - trigger: ":form"
    form: "Hi [[name]], {{form1.other}}"
  - trigger: :plain
    replace: plain text # a comment
other:
  - trigger: ":ignored"
    replace: "no"
"##;
        let found = espanso(yaml).unwrap();
        let s = &found.groups[0].snippets;
        let pairs: Vec<(&str, &str)> = s.iter().map(|(a, t, _)| (a.as_str(), t.as_str())).collect();
        assert_eq!(
            pairs,
            [
                (":hi", "Hello {{there}}{cursor}\n"),
                (":a", "Line one\n  indented\nLine two\n"),
                (":b", "Line one\n  indented\nLine two\n"),
                (":date", "Today is {date:dd/MM/yyyy 'a''t' HH:mm} and {clipboard}"),
                (":form", "Hi {ask:name}, {{{{form1.other}}}}"),
                (":plain", "plain text"),
            ]
        );
        assert!(espanso("nothing: here").is_err());
    }

    #[test]
    fn csv_round_trips_and_imports_skip_what_is_there() {
        let mut lib = Library::starter();
        let text = to_csv(&lib);
        assert!(text.starts_with("abbreviation,text,group\r\n"));
        let found = csv(&text).unwrap();
        assert_eq!(found.count(), lib.all().count());
        assert_eq!(found.groups[0].snippets[3].1, "Thank you for your message. {cursor}\n\nBest regards,", "line breaks and braces survive");
        let before = lib.all().count();
        let result = lib.import(found, "Imported");
        assert_eq!(result, Imported { added: 0, skipped: before }, "every abbreviation is already there");
        let more = csv("btw,\"by the way, \"\"really\"\"\",Work\n;addr,1 Main St\n,,nothing").unwrap();
        let result = lib.import(more, "Imported");
        assert_eq!(result, Imported { added: 2, skipped: 1 });
        let btw = lib.by_abbreviation("btw").unwrap();
        assert_eq!(btw.text, "by the way, \"really\"");
        assert_eq!(lib.group(lib.group_of(btw.id).unwrap()).unwrap().name, "Work");
        assert_eq!(lib.group(lib.group_of(lib.by_abbreviation(";addr").unwrap().id).unwrap()).unwrap().name, "Imported", "no group: named after the source");
        assert!(csv("only one column").is_err());
    }
}
