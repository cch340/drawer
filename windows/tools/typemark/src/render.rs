//! Turning a snippet's text into what's typed: its variables filled in.
//!
//! - `{date}`, `{time}`: now, in Windows' short date and time formats (Settings › Time &
//!   language › Region). `{date:dd MMM yyyy}`, `{time:HH:mm}` give a format of their own, in
//!   Windows' letters: `d dd ddd dddd`, `M MM MMM MMMM`, `yy yyyy`, `h hh H HH`, `mm`, `ss`,
//!   `tt` (AM/PM); text in single quotes is kept as it is.
//! - `{clipboard}`: the text on the clipboard.
//! - `{cursor}`: where the text cursor is left afterwards.
//! - `{ask:Name}`: a blank filled in when the snippet expands (`fields` lists them; a form
//!   asks). `{ask:Name=Sir}` starts with a value; `{ask:Status=Open|Closed}` is a choice of
//!   values, the first chosen to start with. A name used again is the same blank, asked once;
//!   names ignore case.
//! - `{snippet:;sig}`: another snippet's text, put in before anything else (`inline_snippets`),
//!   so its blanks are asked too. At most 5 deep; a snippet that includes itself stops there.
//! - `{if:Name}…{else}…{end}`: the first part when the blank `Name` isn't empty, otherwise the
//!   part after `{else}` (which can be left out). `{if:Name=Sir}` and `{if:Name!=Sir}` compare
//!   it (any case). Blocks can be inside each other.
//! - `{match:1}`: what the first group of a pattern abbreviation caught (`{match:0}` is all
//!   of it).
//! - `{image:C:\path\picture.png}`: a picture; kept as it is here and pasted by `rich`.
//! - `{{` and `}}` type a brace; anything else in braces is typed as it is.

use drawer_win::files::LocalTime;
use std::collections::HashMap;

/// A blank to fill in (`{ask:…}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    /// The value it starts with: what follows `=`, or the first choice.
    pub default: String,
    /// The values to choose from; empty for a text box.
    pub choices: Vec<String>,
}

impl Field {
    /// The key for its value in `render`'s `values`: the name, lowercase.
    pub fn key(&self) -> String {
        self.name.to_lowercase()
    }

    fn parse(arg: &str) -> Option<Field> {
        let (name, rest) = arg.split_once('=').map_or((arg, None), |(n, r)| (n, Some(r)));
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let rest = rest.unwrap_or("");
        let choices: Vec<String> = if rest.contains('|') { rest.split('|').map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect() } else { Vec::new() };
        let default = choices.first().cloned().unwrap_or_else(|| rest.to_string());
        Some(Field { name: name.to_string(), default, choices })
    }
}

/// A piece of a snippet's text.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Token<'a> {
    /// Text as it's typed (`text`) and as it's written in the snippet (`raw`, with `{{`).
    Text { text: &'a str, raw: &'a str },
    /// `{name:arg}`, the name lowercase.
    Var { name: String, arg: Option<&'a str>, raw: &'a str },
}

fn tokens(template: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(i) = rest.find(['{', '}']) {
        if i > 0 {
            out.push(Token::Text { text: &rest[..i], raw: &rest[..i] });
        }
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push(Token::Text { text: &tail[..1], raw: &tail[..2] });
            rest = &tail[2..];
            continue;
        }
        if let Some(after) = tail.strip_prefix('}') {
            out.push(Token::Text { text: "}", raw: "}" });
            rest = after;
            continue;
        }
        let Some(end) = tail.find('}') else {
            out.push(Token::Text { text: tail, raw: tail });
            return out;
        };
        let inside = &tail[1..end];
        let (name, arg) = inside.split_once(':').map_or((inside, None), |(n, a)| (n, Some(a)));
        out.push(Token::Var { name: name.trim().to_ascii_lowercase(), arg, raw: &tail[..=end] });
        rest = &tail[end + 1..];
    }
    if !rest.is_empty() {
        out.push(Token::Text { text: rest, raw: rest });
    }
    out
}

/// `template` with each `{snippet:abbreviation}` replaced by that snippet's text (`lookup`),
/// as written, so the result is a snippet text too.
pub fn inline_snippets(template: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    fn go(template: &str, lookup: &dyn Fn(&str) -> Option<String>, depth: usize, out: &mut String) {
        for token in tokens(template) {
            match token {
                Token::Var { name, arg: Some(arg), raw } if name == "snippet" => match lookup(arg.trim()).filter(|_| depth < 5) {
                    Some(text) => go(&text, lookup, depth + 1, out),
                    None => out.push_str(raw),
                },
                Token::Text { raw, .. } | Token::Var { raw, .. } => out.push_str(raw),
            }
        }
    }
    let mut out = String::with_capacity(template.len());
    go(template, lookup, 0, &mut out);
    out
}

/// The blanks in `template`, in the order they first appear, each name once.
pub fn fields(template: &str) -> Vec<Field> {
    let mut found: Vec<Field> = Vec::new();
    for token in tokens(template) {
        if let Token::Var { name, arg, .. } = token
            && name == "ask"
            && let Some(field) = arg.and_then(Field::parse)
            && !found.iter().any(|f| f.key() == field.key())
        {
            found.push(field);
        }
    }
    found
}

/// The other snippets `template` puts in (`{snippet:…}`), as written.
pub fn included(template: &str) -> Vec<String> {
    tokens(template)
        .into_iter()
        .filter_map(|t| match t {
            Token::Var { name, arg: Some(arg), .. } if name == "snippet" => Some(arg.trim().to_string()),
            _ => None,
        })
        .collect()
}

/// The formats `{date}` and `{time}` use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formats {
    pub date: String,
    pub time: String,
}

impl Default for Formats {
    fn default() -> Self {
        Formats { date: "yyyy-MM-dd".into(), time: "HH:mm".into() }
    }
}

impl Formats {
    /// Windows' short date and time formats, as set in Region settings.
    pub fn from_windows() -> Formats {
        let read = |name| drawer_win::registry::read_string(r"Control Panel\International", Some(name)).filter(|s| !s.trim().is_empty());
        let defaults = Formats::default();
        Formats { date: read("sShortDate").unwrap_or(defaults.date), time: read("sShortTime").unwrap_or(defaults.time) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    /// Characters after `{cursor}`: how far to move back once it's typed.
    pub cursor_back: usize,
}

/// The key in `render`'s `values` for what group `n` of a pattern caught.
pub fn match_key(n: usize) -> String {
    format!("match:{n}")
}

/// Whether `{if:cond}` holds: `Name`, `Name=value` or `Name!=value`.
fn holds(cond: &str, value: &dyn Fn(&str) -> String) -> bool {
    if let Some((name, want)) = cond.split_once("!=") {
        return !value(name).trim().eq_ignore_ascii_case(want.trim());
    }
    if let Some((name, want)) = cond.split_once('=') {
        return value(name).trim().to_lowercase() == want.trim().to_lowercase();
    }
    !value(cond).trim().is_empty()
}

/// `template` with its variables filled in. `clipboard` is asked only when it's used. Blanks
/// take their value from `values` (keyed by `Field::key`), or their default; what a pattern
/// caught is under `match_key`.
pub fn render(template: &str, now: &LocalTime, formats: &Formats, clipboard: &mut dyn FnMut() -> Option<String>, values: &HashMap<String, String>) -> Rendered {
    let defaults: HashMap<String, String> = fields(template).into_iter().map(|f| (f.key(), f.default)).collect();
    let value = |name: &str| {
        let key = name.trim().to_lowercase();
        values.get(&key).or(defaults.get(&key)).cloned().unwrap_or_default()
    };
    let mut out = String::with_capacity(template.len());
    let mut cursor = None;
    // Each `{if}` open: whether its part being read is used, and whether `{else}` came.
    let mut blocks: Vec<(bool, bool, bool)> = Vec::new();
    let mut on = true;
    for token in tokens(template) {
        let (name, arg, raw) = match token {
            Token::Text { text, .. } => {
                if on {
                    out.push_str(text);
                }
                continue;
            }
            Token::Var { name, arg, raw } => (name, arg, raw),
        };
        match (name.as_str(), arg) {
            ("if", Some(cond)) => {
                let yes = holds(cond, &value);
                blocks.push((on, yes, false));
                on = on && yes;
                continue;
            }
            ("else", None) if !blocks.is_empty() => {
                if let Some((outer, yes, seen_else)) = blocks.last_mut()
                    && !*seen_else
                {
                    *seen_else = true;
                    on = *outer && !*yes;
                }
                continue;
            }
            ("end", None) if !blocks.is_empty() => {
                if let Some((outer, _, _)) = blocks.pop() {
                    on = outer;
                }
                continue;
            }
            _ => {}
        }
        if !on {
            continue;
        }
        match (name.as_str(), arg) {
            ("date", _) => out.push_str(&format_time(arg.unwrap_or(&formats.date), now)),
            ("time", _) => out.push_str(&format_time(arg.unwrap_or(&formats.time), now)),
            ("clipboard", None) => out.push_str(&clipboard().unwrap_or_default()),
            ("cursor", None) => {
                cursor.get_or_insert(out.len());
            }
            ("ask", Some(a)) if Field::parse(a).is_some() => out.push_str(&value(&Field::parse(a).map(|f| f.name).unwrap_or_default())),
            ("match", Some(n)) if n.trim().parse::<usize>().is_ok() => {
                out.push_str(values.get(&match_key(n.trim().parse().unwrap_or(0))).map_or("", String::as_str));
            }
            _ => out.push_str(raw),
        }
    }
    let cursor_back = cursor.map_or(0, |at| out[at..].chars().filter(|c| *c != '\r').count());
    Rendered { text: out, cursor_back }
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// `t` in a Windows date or time format (`d/M/yyyy`, `h:mm tt`).
pub fn format_time(format: &str, t: &LocalTime) -> String {
    let mut out = String::new();
    let chars: Vec<char> = format.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            let end = chars[i + 1..].iter().position(|x| *x == '\'').map_or(chars.len(), |p| i + 1 + p);
            out.extend(&chars[i + 1..end]);
            i = end + 1;
            continue;
        }
        let run = chars[i..].iter().take_while(|x| **x == c).count();
        let day = DAYS.get(t.weekday as usize).copied().unwrap_or("");
        let month = MONTHS.get((t.month as usize).wrapping_sub(1)).copied().unwrap_or("");
        let hour12 = match t.hour % 12 {
            0 => 12,
            h => h,
        };
        let number = |n: u16, wide: bool| if wide { format!("{n:02}") } else { n.to_string() };
        match c {
            'd' => out.push_str(&match run {
                1 | 2 => number(t.day, run == 2),
                3 => day.chars().take(3).collect(),
                _ => day.to_string(),
            }),
            'M' => out.push_str(&match run {
                1 | 2 => number(t.month, run == 2),
                3 => month.chars().take(3).collect(),
                _ => month.to_string(),
            }),
            'y' => out.push_str(&match run {
                1 => (t.year % 100).to_string(),
                2 => format!("{:02}", t.year % 100),
                _ => format!("{:04}", t.year),
            }),
            'h' => out.push_str(&number(hour12, run >= 2)),
            'H' => out.push_str(&number(t.hour, run >= 2)),
            'm' => out.push_str(&number(t.minute, run >= 2)),
            's' => out.push_str(&number(t.second, run >= 2)),
            't' => {
                let ampm = if t.hour < 12 { "AM" } else { "PM" };
                out.push_str(if run == 1 { &ampm[..1] } else { ampm });
            }
            _ => out.extend(std::iter::repeat_n(c, run)),
        }
        i += run;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sunday 20 December 2026, 2:05:09 PM.
    const NOW: LocalTime = LocalTime { year: 2026, month: 12, day: 20, hour: 14, minute: 5, second: 9, weekday: 0 };

    fn r(template: &str) -> Rendered {
        let formats = Formats { date: "d/M/yyyy".into(), time: "h:mm tt".into() };
        render(template, &NOW, &formats, &mut || Some("copied".into()), &HashMap::new())
    }

    #[test]
    fn variables_are_filled_in() {
        assert_eq!(r("{date}").text, "20/12/2026");
        assert_eq!(r("{time}").text, "2:05 PM");
        assert_eq!(r("On {date:dddd, d MMMM yyyy} at {time:HH:mm:ss}").text, "On Sunday, 20 December 2026 at 14:05:09");
        assert_eq!(r("{DATE:ddd dd-MMM-yy}").text, "Sun 20-Dec-26");
        assert_eq!(r("Re: {clipboard}").text, "Re: copied");
        assert_eq!(r("{date:'Week of' d MMM}").text, "Week of 20 Dec");
    }

    #[test]
    fn the_cursor_is_counted_back_from_the_end() {
        let out = r("Dear {cursor},\n\nThanks");
        assert_eq!(out.text, "Dear ,\n\nThanks");
        assert_eq!(out.cursor_back, ",\n\nThanks".chars().count());
        assert_eq!(r("no cursor").cursor_back, 0);
        assert_eq!(r("{cursor}x{cursor}y").cursor_back, 2, "the first one counts");
    }

    #[test]
    fn braces_and_unknown_names_are_typed_as_they_are() {
        assert_eq!(r("{{date}}").text, "{date}");
        assert_eq!(r("{name} and {").text, "{name} and {");
        assert_eq!(r("a } b").text, "a } b");
        assert_eq!(r("{cursor:x}").text, "{cursor:x}");
        let mut asked = false;
        let mut clipboard = || {
            asked = true;
            None
        };
        render("plain", &NOW, &Formats::default(), &mut clipboard, &HashMap::new());
        assert!(!asked, "the clipboard is read only when used");
    }

    #[test]
    fn blanks_are_listed_once_in_order() {
        let found = fields("Hi {ask:Name},\n{ask: Order no } is {ask:Status=sent|ready | late}. Bye {ASK:name=x} {ask:} {ask:Who=Sir}");
        let names: Vec<_> = found.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Name", "Order no", "Status", "Who"], "the same name once, empty names skipped");
        assert_eq!(found[2].choices, ["sent", "ready", "late"]);
        assert_eq!(found[2].default, "sent", "a choice starts with the first");
        assert_eq!(found[3].default, "Sir");
        assert!(found[0].choices.is_empty() && found[0].default.is_empty());
        assert!(fields("{{ask:Name}} {date}").is_empty());
    }

    #[test]
    fn blanks_are_filled_from_the_values_or_their_defaults() {
        let values = HashMap::from([("name".to_string(), "Ana {date}".to_string())]);
        let out = render("Hi {ask:Name}, {ask:Status=sent|late}. {cursor}Bye {ask:NAME}{ask:}", &NOW, &Formats::default(), &mut || None, &values);
        assert_eq!(out.text, "Hi Ana {date}, sent. Bye Ana {date}{ask:}", "values are typed as they are");
        assert_eq!(out.cursor_back, "Bye Ana {date}{ask:}".chars().count());
    }

    #[test]
    fn snippets_are_put_in_and_a_loop_stops() {
        let lookup = |a: &str| match a {
            ";sig" => Some("Best, {ask:Me=Ana} {{x}}".to_string()),
            ";loop" => Some("again {snippet:;loop}".to_string()),
            _ => None,
        };
        assert_eq!(inline_snippets("Hi {snippet: ;sig }", &lookup), "Hi Best, {ask:Me=Ana} {{x}}", "written as it is, braces too");
        assert_eq!(fields(&inline_snippets("{snippet:;sig}", &lookup))[0].name, "Me", "its blanks are asked");
        assert_eq!(inline_snippets("{snippet:;nope}", &lookup), "{snippet:;nope}");
        let looped = inline_snippets("{snippet:;loop}", &lookup);
        assert_eq!(looped.matches("again").count(), 5, "five deep, then left as written: {looped}");
        assert_eq!(included("a {snippet:;sig} b {snippet:x}"), [";sig", "x"]);
    }

    #[test]
    fn if_blocks_follow_the_blanks() {
        let fill = |template: &str, pairs: &[(&str, &str)]| {
            let values = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            render(template, &NOW, &Formats::default(), &mut || None, &values).text
        };
        let t = "{ask:Status=sent|late}{if:status=late}Sorry for the wait. {else}Good news! {end}Bye";
        assert_eq!(fill(t, &[]), "sentGood news! Bye", "the default counts");
        assert_eq!(fill(t, &[("status", "LATE")]), "LATESorry for the wait. Bye", "any case");
        let t = "{if:Name}Dear {ask:Name}{if:Name!=sir}!{end}{else}Hello{end}";
        assert_eq!(fill(t, &[("name", "Ana")]), "Dear Ana!");
        assert_eq!(fill(t, &[("name", "Sir")]), "Dear Sir", "nested");
        assert_eq!(fill(t, &[("name", " ")]), "Hello");
        assert_eq!(fill("{end} {else} {if:x}never", &[]), "{end} {else} ", "stray ones are typed; an open one runs to the end");
        let out = render("{if:x}{cursor}{end}a{cursor}b", &NOW, &Formats::default(), &mut || None, &HashMap::new());
        assert_eq!((out.text.as_str(), out.cursor_back), ("ab", 1), "a cursor in a part not used doesn't count");
    }

    #[test]
    fn what_a_pattern_caught_is_typed() {
        let values = HashMap::from([(match_key(0), "#12".to_string()), (match_key(1), "12".to_string())]);
        assert_eq!(render("Ticket {match:1} ({match:0}) {match:7}{match:x}", &NOW, &Formats::default(), &mut || None, &values).text, "Ticket 12 (#12) {match:x}");
    }

    #[test]
    fn hours_and_midnight() {
        let midnight = LocalTime { hour: 0, ..NOW };
        assert_eq!(format_time("h tt", &midnight), "12 AM");
        assert_eq!(format_time("HH t", &midnight), "00 A");
        assert_eq!(format_time("yyyy-MM-dd", &NOW), "2026-12-20");
    }
}
