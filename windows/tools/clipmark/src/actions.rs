//! Text actions: what each one makes of a piece of text. Nothing here knows about windows, the
//! clipboard or Clipmark, so the actions could move to a tool of their own. The panel is in
//! `actions_panel`; getting the selection and putting the result back is in `app`.
//!
//! Text comes in and goes out with `\n` line ends (`normalized`, and `for_clipboard` on the way out).

use std::collections::HashSet;

/// Longer text than this (in characters) isn't worked on.
pub const MAX_CHARS: usize = 500_000;

/// The most of a selection that's searched for, in characters.
const MAX_SEARCH: usize = 200;

/// Its names are in the settings and in `.drawer` files (`tidyJson`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// Finds the text in the clipboard history. The only one that makes no text of its own.
    Search,
    Upper,
    Lower,
    Title,
    JoinLines,
    TrimSpaces,
    UniqueLines,
    TidyJson,
    Timestamp,
    CleanLinks,
    Sum,
}

/// What an action made of the text.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Outcome {
    pub text: String,
    /// Something to say about it under the result.
    pub note: Option<String>,
    /// The result says something about the text rather than replacing it, so it's only copied.
    pub copy_only: bool,
    /// This text is what the action is for (JSON, a timestamp…), so it's listed first.
    pub fits: bool,
}

impl Outcome {
    fn new(text: String) -> Outcome {
        Outcome { text, note: None, copy_only: false, fits: false }
    }

    fn fitting(text: String, note: Option<String>) -> Outcome {
        Outcome { text, note, copy_only: false, fits: true }
    }
}

/// An action and what it makes of the text; `None` when it would change nothing.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub action: Action,
    pub outcome: Option<Outcome>,
}

/// Seconds local time is ahead of UTC, at a moment in UTC (seconds since 1970).
pub type Offset<'a> = &'a dyn Fn(i64) -> i64;

impl Action {
    pub const ALL: [Action; 11] = [
        Action::Search,
        Action::Upper,
        Action::Lower,
        Action::Title,
        Action::JoinLines,
        Action::TrimSpaces,
        Action::UniqueLines,
        Action::TidyJson,
        Action::Timestamp,
        Action::CleanLinks,
        Action::Sum,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Action::Search => "Search my clips",
            Action::Upper => "UPPERCASE",
            Action::Lower => "lowercase",
            Action::Title => "Title Case",
            Action::JoinLines => "Remove line breaks",
            Action::TrimSpaces => "Trim extra spaces",
            Action::UniqueLines => "Remove duplicate lines",
            Action::TidyJson => "Tidy JSON",
            Action::Timestamp => "Convert timestamp",
            Action::CleanLinks => "Remove link tracking",
            Action::Sum => "Add up numbers",
        }
    }

    /// Other words that find it.
    fn keywords(self) -> &'static str {
        match self {
            Action::Search => "find look up clipboard history",
            Action::Upper => "capitals caps case",
            Action::Lower => "small case",
            Action::Title => "capitalize",
            Action::JoinLines => "join newline unwrap pdf",
            Action::TrimSpaces => "whitespace blank clean",
            Action::UniqueLines => "unique dedupe repeated",
            Action::TidyJson => "format pretty indent",
            Action::Timestamp => "unix epoch date time",
            Action::CleanLinks => "url utm strip clean",
            Action::Sum => "total sum plus calculate",
        }
    }

    /// Why there's nothing to do.
    pub fn nothing(self) -> &'static str {
        match self {
            Action::Search => "There's no text to search for.",
            Action::Upper | Action::Lower | Action::Title => "It's like that already.",
            Action::JoinLines => "There are no line breaks in it.",
            Action::TrimSpaces => "There are no extra spaces or blank lines in it.",
            Action::UniqueLines => "No line is in it twice.",
            Action::TidyJson => "It isn't JSON, or it's tidy already.",
            Action::Timestamp => "It isn't a timestamp (1766534400) or a date (2025-12-24 08:00).",
            Action::CleanLinks => "There's no link with tracking in it.",
            Action::Sum => "There aren't two or more numbers in it.",
        }
    }

    /// Whether every word of `query` is in its title or keywords.
    pub fn matches(self, query: &str) -> bool {
        let words = format!("{} {}", self.title(), self.keywords()).to_lowercase();
        query.to_lowercase().split_whitespace().all(|w| words.contains(w))
    }

    /// What it makes of `text`, or `None` when it would change nothing.
    pub fn apply(self, text: &str, offset: Offset) -> Option<Outcome> {
        let outcome = match self {
            // What to search for, even when that's all of the text.
            Action::Search => {
                return search_term(text).map(|term| Outcome { note: Some("Opens the clipboard history with the clips that have this.".into()), ..Outcome::new(term) });
            }
            Action::Upper => Outcome::new(text.to_uppercase()),
            Action::Lower => Outcome::new(text.to_lowercase()),
            Action::Title => Outcome::new(title_case(text)),
            Action::JoinLines => Outcome::new(join_lines(text)?),
            Action::TrimSpaces => Outcome::new(trim_spaces(text)),
            Action::UniqueLines => Outcome::new(unique_lines(text)),
            Action::TidyJson => Outcome::fitting(tidy_json(text)?, None),
            Action::Timestamp => timestamp(text, offset)?,
            Action::CleanLinks => Outcome::fitting(clean_links(text), None),
            Action::Sum => sum(text)?,
        };
        (outcome.text != text).then_some(outcome)
    }
}

/// Every action over `text`: first those it's made for, then those that change something, then
/// the rest.
pub fn entries(text: &str, offset: Offset) -> Vec<Entry> {
    let mut all: Vec<Entry> = Action::ALL.into_iter().map(|action| Entry { action, outcome: action.apply(text, offset) }).collect();
    all.sort_by_key(|e| match &e.outcome {
        Some(o) if o.fits => 0,
        Some(_) => 1,
        None => 2,
    });
    all
}

/// What to look for in the history: the first line with anything on it, without the comma or full
/// stop it ends with (a clip may have it in another place), and not more than `MAX_SEARCH`.
pub fn search_term(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let bare = line.trim_end_matches([',', '.', ';', ':']).trim_end();
    Some(if bare.is_empty() { line } else { bare }.chars().take(MAX_SEARCH).collect())
}

/// `text` with `\n` line ends.
pub fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// `text` as Windows apps want it on the clipboard, with `\r\n` line ends.
pub fn for_clipboard(text: &str) -> String {
    normalized(text).replace('\n', "\r\n")
}

// ---------------------------------------------------------------------------------------
// Case

/// Each word's first letter in capitals and the rest small. A word all in capitals (NASA) stays,
/// unless the whole text is in capitals.
fn title_case(text: &str) -> String {
    let shouting = !text.chars().any(char::is_lowercase);
    let mut out = String::with_capacity(text.len());
    for word in text.split_inclusive(|c: char| c.is_whitespace() || matches!(c, '-' | '/' | '—' | '–')) {
        let letters = word.chars().filter(|c| c.is_alphabetic()).count();
        if !shouting && letters > 1 && !word.chars().any(char::is_lowercase) {
            out.push_str(word);
            continue;
        }
        let mut first = true;
        for c in word.chars() {
            if first && c.is_alphanumeric() {
                first = false;
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------
// Lines and spaces

/// Lines joined with a space, as text copied from a PDF needs. A blank line still separates
/// paragraphs. Chinese and Japanese lines join without a space, and so does a word broken
/// after a hyphen. `None` when it's one line.
fn join_lines(text: &str) -> Option<String> {
    if !text.trim().contains('\n') {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut blank = false;
    for line in text.split('\n').map(str::trim) {
        let Some(next) = line.chars().next() else {
            blank = true;
            continue;
        };
        if !out.is_empty() {
            if blank {
                out.push_str("\n\n");
            } else {
                let mut back = out.chars().rev();
                let (last, before) = (back.next().unwrap_or(' '), back.next().unwrap_or(' '));
                let broken = last == '-' && before.is_alphanumeric() && next.is_alphanumeric();
                if !broken && !(is_unspaced(last) && is_unspaced(next)) {
                    out.push(' ');
                }
            }
        }
        blank = false;
        out.push_str(line);
    }
    Some(out)
}

/// Whether `c` belongs to a script written without spaces between words (Chinese, Japanese),
/// their punctuation included.
fn is_unspaced(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x2_0000..=0x3_FFFF)
}

/// Runs of spaces become one, lines lose the spaces at their ends, and several blank lines
/// become one. Tabs stay: they separate a table's columns.
fn trim_spaces(text: &str) -> String {
    let is_space = |c: char| matches!(c, ' ' | '\u{a0}' | '\u{3000}');
    let mut lines: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let mut out = String::with_capacity(line.len());
        let mut gap = false;
        for c in line.trim_matches(is_space).chars() {
            if is_space(c) {
                gap = true;
                continue;
            }
            if std::mem::take(&mut gap) {
                out.push(' ');
            }
            out.push(c);
        }
        if out.is_empty() && lines.last().is_none_or(String::is_empty) {
            continue;
        }
        lines.push(out);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let mut out = lines.join("\n");
    if text.ends_with('\n') && !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Each line once, where it first is. Blank lines stay.
fn unique_lines(text: &str) -> String {
    let mut seen = HashSet::new();
    let kept: Vec<&str> = text.split('\n').filter(|l| l.trim().is_empty() || seen.insert(l.trim_end())).collect();
    kept.join("\n")
}

// ---------------------------------------------------------------------------------------
// JSON

/// JSON indented by two spaces. Only the space between things changes: the order, the numbers
/// and the strings stay exactly as written. `None` when it isn't an object or a list.
fn tidy_json(text: &str) -> Option<String> {
    let json = text.trim();
    if !json.starts_with(['{', '[']) || serde_json::from_str::<serde::de::IgnoredAny>(json).is_err() {
        return None;
    }
    let mut out = String::with_capacity(json.len() * 2);
    let mut depth = 0usize;
    let new_line = |out: &mut String, depth: usize| {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", depth));
    };
    let mut chars = json.chars().filter({
        // Drops the space between things, and none inside a string.
        let (mut quoted, mut escaped) = (false, false);
        move |c: &char| {
            if quoted {
                match *c {
                    _ if escaped => escaped = false,
                    '\\' => escaped = true,
                    '"' => quoted = false,
                    _ => {}
                }
                return true;
            }
            quoted = *c == '"';
            !c.is_ascii_whitespace()
        }
    }).peekable();
    let (mut quoted, mut escaped) = (false, false);
    while let Some(c) = chars.next() {
        if quoted {
            out.push(c);
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match c {
            '{' | '[' => {
                out.push(c);
                if let Some(end) = chars.next_if(|n| matches!(n, '}' | ']')) {
                    out.push(end);
                } else {
                    depth += 1;
                    new_line(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                new_line(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                new_line(&mut out, depth);
            }
            ':' => out.push_str(": "),
            _ => {
                quoted = c == '"';
                out.push(c);
            }
        }
    }
    (out != json).then_some(out)
}

// ---------------------------------------------------------------------------------------
// Timestamps

const DAY: i64 = 86_400;

/// Days from 1970-01-01 to a date (Howard Hinnant's `days_from_civil`).
fn days_from_date(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// The date that many days after 1970-01-01.
fn date_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// "2025-12-24 08:00:00", for seconds since 1970 where they're counted.
fn date_time(seconds: i64) -> String {
    let (y, m, d) = date_from_days(seconds.div_euclid(DAY));
    let s = seconds.rem_euclid(DAY);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn zone_name(offset: i64) -> String {
    let minutes = offset.abs() / 60;
    format!("{}{:02}:{:02}", if offset < 0 { '-' } else { '+' }, minutes / 60, minutes % 60)
}

/// A Unix timestamp as local date and time, or a date as a Unix timestamp.
fn timestamp(text: &str, offset: Offset) -> Option<Outcome> {
    let text = text.trim().trim_matches('"');
    if text.bytes().all(|b| b.is_ascii_digit()) {
        // Seconds, milliseconds or microseconds, by how long it is.
        let per_second = match text.len() {
            10 => 1,
            13 => 1_000,
            16 => 1_000_000,
            _ => return None,
        };
        let n: i64 = text.parse().ok()?;
        let seconds = n / per_second;
        let fraction = if per_second == 1 { String::new() } else { format!(".{:0w$}", n % per_second, w = text.len() - 10) };
        let ahead = offset(seconds);
        let note = format!("{}{fraction} in UTC", date_time(seconds));
        return Some(Outcome::fitting(format!("{}{fraction} {}", date_time(seconds + ahead), zone_name(ahead)), Some(note)));
    }
    let (written, milliseconds, zone) = parse_date(text)?;
    let seconds = match zone {
        Some(ahead) => written - ahead,
        // Twice, because the offset is asked for at a moment in UTC.
        None => written - offset(written - offset(written)),
    };
    let unit = if milliseconds.is_some() { "In milliseconds" } else { "In seconds" };
    let note = if zone.is_some() { format!("{unit}.") } else { format!("{unit}, taking it as local time.") };
    let stamp = milliseconds.map_or(seconds, |ms| seconds * 1000 + ms);
    Some(Outcome::fitting(stamp.to_string(), Some(note)))
}

/// Reads "2025-12-24", "2025-12-24 08:00", "2025-12-24T08:00:00.123Z", "2025/12/24 08:00:00 +08:00":
/// seconds as written, milliseconds if there are any, and the zone's offset if it's given.
fn parse_date(text: &str) -> Option<(i64, Option<i64>, Option<i64>)> {
    fn number(rest: &mut &str, digits: usize) -> Option<i64> {
        let part = rest.get(..digits).filter(|p| p.bytes().all(|b| b.is_ascii_digit()))?;
        *rest = &rest[digits..];
        part.parse().ok()
    }
    fn skip(rest: &mut &str, c: char) -> Option<()> {
        *rest = rest.strip_prefix(c)?;
        Some(())
    }
    let mut rest = text;
    let year = number(&mut rest, 4)?;
    let separator = rest.chars().next().filter(|c| matches!(c, '-' | '/'))?;
    skip(&mut rest, separator)?;
    let month = number(&mut rest, 2)?;
    skip(&mut rest, separator)?;
    let day = number(&mut rest, 2)?;
    // A date that isn't one (31 February) comes back as another.
    if year < 1601 || !(1..=12).contains(&month) || !(1..=31).contains(&day) || date_from_days(days_from_date(year, month, day)) != (year, month, day) {
        return None;
    }
    let mut seconds = days_from_date(year, month, day) * DAY;
    if rest.is_empty() {
        return Some((seconds, None, None));
    }
    rest = rest.strip_prefix(['T', 't', ' '])?;
    let hour = number(&mut rest, 2)?;
    skip(&mut rest, ':')?;
    let minute = number(&mut rest, 2)?;
    let second = if skip(&mut rest, ':').is_some() { number(&mut rest, 2)? } else { 0 };
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    seconds += hour * 3600 + minute * 60 + second;
    let mut milliseconds = None;
    if skip(&mut rest, '.').is_some() {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        milliseconds = format!("{:0<3}", &rest[..digits.min(3)]).parse().ok();
        rest = &rest[digits..];
    }
    let zone = match rest.trim() {
        "" => None,
        "Z" | "z" | "UTC" | "GMT" => Some(0),
        z => {
            let sign = match z.chars().next()? {
                '+' => 1,
                '-' => -1,
                _ => return None,
            };
            let mut z = &z[1..];
            let hours = number(&mut z, 2)?;
            let _ = skip(&mut z, ':');
            let minutes = if z.is_empty() { 0 } else { number(&mut z, 2)? };
            if !z.is_empty() || hours > 14 || minutes > 59 {
                return None;
            }
            Some(sign * (hours * 3600 + minutes * 60))
        }
    };
    Some((seconds, milliseconds, zone))
}

// ---------------------------------------------------------------------------------------
// Links

/// Tracking that means the same on every site.
const TRACKING: [&str; 26] = [
    "fbclid", "gclid", "dclid", "gbraid", "wbraid", "msclkid", "yclid", "twclid", "ttclid", "li_fat_id", "mc_cid", "mc_eid", "mkt_tok", "igshid", "igsh", "_hsenc",
    "_hsmi", "_ga", "_gl", "vero_id", "oly_enc_id", "oly_anon_id", "wickedid", "srsltid", "ref_src", "mibextid",
];

/// Names that are tracking only on some sites; elsewhere they can mean something.
const SITE_TRACKING: [(&[&str], &[&str]); 8] = [
    (&["youtube.com", "youtu.be"], &["si", "feature", "pp"]),
    (&["spotify.com"], &["si"]),
    (&["x.com", "twitter.com"], &["s", "t"]),
    (&["tiktok.com"], &["_r", "_t", "is_from_webapp", "sender_device"]),
    (&["linkedin.com"], &["trk", "trackingid", "lipi", "rcm"]),
    (&["facebook.com"], &["__tn__", "__cft__[0]"]),
    (&["taobao.com", "tmall.com", "aliexpress.com", "alibaba.com", "1688.com"], &["spm", "scm"]),
    (&["shopee.com.my", "shopee.sg", "shopee.co.id", "shopee.co.th", "shopee.ph", "shopee.vn", "shopee.tw"], &["sp_atk", "xptdk"]),
];

fn is_tracking(name: &str, host: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if name.starts_with("utm_") || TRACKING.contains(&name.as_str()) {
        return true;
    }
    if host.starts_with("amazon.") || host.contains(".amazon.") {
        return name == "ref" || name == "ref_" || name.starts_with("pd_rd_") || name.starts_with("pf_rd_");
    }
    SITE_TRACKING.iter().any(|(sites, names)| names.contains(&name.as_str()) && sites.iter().any(|s| host == *s || host.strip_suffix(s).is_some_and(|h| h.ends_with('.'))))
}

/// `text` with the tracking taken out of its links, and everything else as it was.
fn clean_links(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(start) = lower[at..].find("http").map(|i| at + i) {
        let scheme = ["https://", "http://"].into_iter().find(|s| lower[start..].starts_with(s)).map_or(0, str::len);
        if scheme == 0 {
            out.push_str(&text[at..start + 4]);
            at = start + 4;
            continue;
        }
        let end = text[start..].find(ends_link).map_or(text.len(), |i| start + i);
        let link = without_punctuation(&text[start..end]);
        out.push_str(&text[at..start]);
        out.push_str(&clean_link(link, scheme));
        at = start + link.len();
    }
    out.push_str(&text[at..]);
    out
}

fn ends_link(c: char) -> bool {
    c.is_whitespace() || c.is_control() || "<>\"'`|\\^{}，。！？；：、（）【】《》「」“”‘’".contains(c)
}

/// A link without the punctuation of the sentence it's in.
fn without_punctuation(mut link: &str) -> &str {
    loop {
        let shorter = match link.chars().last() {
            Some('.' | ',' | ';' | ':' | '!' | '?') => &link[..link.len() - 1],
            Some(')') if link.matches(')').count() > link.matches('(').count() => &link[..link.len() - 1],
            Some(']') if link.matches(']').count() > link.matches('[').count() => &link[..link.len() - 1],
            _ => return link,
        };
        link = shorter;
    }
}

fn clean_link(link: &str, scheme: usize) -> String {
    let (page, fragment) = link.find('#').map_or((link, ""), |i| link.split_at(i));
    let Some((base, query)) = page.split_once('?') else { return link.to_string() };
    let host = base[scheme..].split('/').next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default().split(':').next().unwrap_or_default().to_ascii_lowercase();
    let kept: Vec<&str> = query.split('&').filter(|p| !is_tracking(p.split('=').next().unwrap_or_default(), &host)).collect();
    if kept.is_empty() { format!("{base}{fragment}") } else { format!("{base}?{}{fragment}", kept.join("&")) }
}

// ---------------------------------------------------------------------------------------
// Adding up

/// A number as written: `digits` with `decimals` of them after the point.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Number {
    digits: i128,
    decimals: u32,
    commas: bool,
}

const SYMBOLS: [char; 8] = ['$', '€', '£', '¥', '￥', '₹', '₩', '฿'];
const CODES: [&str; 20] =
    ["US$", "S$", "A$", "HK$", "NT$", "RM", "MYR", "USD", "SGD", "EUR", "GBP", "CNY", "RMB", "JPY", "HKD", "TWD", "THB", "IDR", "AUD", "Rp"];

/// A whole word that is a number: "1,200.50", "-3", "RM12.00", "(5.00)" (minus, as in accounts), "5%".
/// Not a date, a time, an ID with letters or one with zeros in front.
fn number(word: &str) -> Option<Number> {
    let mut w = word.trim_matches(['"', '\'', '“', '”']).trim_end_matches([',', ';', ':', '.']);
    let mut minus = false;
    if let Some(inside) = w.strip_prefix('(') {
        minus = w.ends_with(')');
        w = inside;
    }
    w = w.strip_suffix(')').unwrap_or(w);
    let sign = |w: &mut &str, minus: &mut bool| {
        if let Some(rest) = w.strip_prefix(['-', '−']) {
            (*w, *minus) = (rest, true);
        } else if let Some(rest) = w.strip_prefix('+') {
            *w = rest;
        }
    };
    sign(&mut w, &mut minus);
    w = CODES.iter().find_map(|c| w.strip_prefix(c)).or_else(|| w.strip_prefix(SYMBOLS)).unwrap_or(w);
    sign(&mut w, &mut minus);
    w = CODES.iter().find_map(|c| w.strip_suffix(c)).or_else(|| w.strip_suffix(SYMBOLS)).or_else(|| w.strip_suffix('%')).unwrap_or(w);
    let (whole, part) = w.split_once('.').unwrap_or((w, ""));
    let digits_only = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let commas = whole.contains(',');
    if commas {
        let mut groups = whole.split(',');
        let first = groups.next().unwrap_or_default();
        if !(1..=3).contains(&first.len()) || !groups.all(|g| g.len() == 3) {
            return None;
        }
    }
    let whole = whole.replace(',', "");
    if whole.len() + part.len() == 0 || !digits_only(&whole) || !digits_only(part) || (whole.len() > 1 && whole.starts_with('0')) {
        return None;
    }
    let digits: i128 = format!("{whole}{part}").parse().ok()?;
    Some(Number { digits: if minus { -digits } else { digits }, decimals: part.len() as u32, commas })
}

fn written(n: Number) -> String {
    let digits = format!("{:0w$}", n.digits.unsigned_abs(), w = n.decimals as usize + 1);
    let (whole, part) = digits.split_at(digits.len() - n.decimals as usize);
    let mut out = String::from(if n.digits < 0 { "-" } else { "" });
    for (i, c) in whole.chars().enumerate() {
        if n.commas && i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if !part.is_empty() {
        out.push('.');
        out.push_str(part);
    }
    out
}

/// The numbers in `text` added up, exactly (no rounding), saying which they were. "." is the
/// decimal point and "," groups thousands or separates numbers. `None` for fewer than two.
fn sum(text: &str) -> Option<Outcome> {
    let mut found: Vec<Number> = Vec::new();
    let mut words = 0;
    for line in text.split('\n') {
        let parts: Vec<&str> = line.split(|c: char| c.is_whitespace() || matches!(c, '|' | ';' | '=')).filter(|w| !w.is_empty()).collect();
        for (i, word) in parts.iter().enumerate() {
            // "1." or "2)" at the start of a line numbers the line.
            let marks_line = i == 0 && parts.len() > 1 && word.strip_suffix(['.', ')']).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
            if marks_line {
                continue;
            }
            words += 1;
            if let Some(n) = number(word) {
                found.push(n);
            } else if let Some(list) = [',', '+'].iter().find_map(|c| word.contains(*c).then(|| word.split(*c).filter(|w| !w.is_empty()).map(number).collect::<Option<Vec<_>>>()).flatten()) {
                found.extend(list);
            }
        }
    }
    if found.len() < 2 {
        return None;
    }
    let decimals = found.iter().map(|n| n.decimals).max().unwrap_or(0);
    let mut total: i128 = 0;
    for n in &found {
        total = total.checked_add(n.digits.checked_mul(10i128.checked_pow(decimals - n.decimals)?)?)?;
    }
    const SHOWN: usize = 20;
    let mut list = String::new();
    for n in found.iter().take(SHOWN) {
        if n.digits < 0 {
            list.push_str(if list.is_empty() { "-" } else { " - " });
        } else if !list.is_empty() {
            list.push_str(" + ");
        }
        list.push_str(&written(Number { digits: n.digits.abs(), ..*n }));
    }
    if found.len() > SHOWN {
        list.push_str(" …");
    }
    let text = written(Number { digits: total, decimals, commas: found.iter().any(|n| n.commas) });
    Some(Outcome { text, note: Some(format!("{} numbers: {list}", found.len())), copy_only: true, fits: found.len() * 2 >= words })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Eight hours ahead, all year.
    fn kl(_: i64) -> i64 {
        8 * 3600
    }

    fn run(action: Action, text: &str) -> Option<String> {
        action.apply(text, &kl).map(|o| o.text)
    }

    fn is(action: Action, text: &str, expected: &str) {
        assert_eq!(run(action, text).as_deref(), Some(expected), "{action:?} of {text:?}");
    }

    #[test]
    fn case() {
        is(Action::Upper, "Hello, wörld", "HELLO, WÖRLD");
        is(Action::Lower, "Hello, WÖRLD", "hello, wörld");
        is(Action::Title, "the NASA report isn't well-known (yet)", "The NASA Report Isn't Well-Known (Yet)");
        is(Action::Title, "THE WHOLE LINE", "The Whole Line");
        is(Action::Title, "3rd time\nlucky", "3rd Time\nLucky");
        assert_eq!(run(Action::Upper, "ABC 123"), None, "nothing to change");
    }

    #[test]
    fn line_breaks() {
        is(Action::JoinLines, "copied from\n  a PDF\n\n\nnext paragraph\nhere\n", "copied from a PDF\n\nnext paragraph here");
        is(Action::JoinLines, "a well-\nknown thing - \nreally", "a well-known thing - really");
        is(Action::JoinLines, "你好\n世界\nhello", "你好世界 hello");
        assert_eq!(run(Action::JoinLines, "one line\n"), None);
    }

    #[test]
    fn spaces_and_blank_lines() {
        is(Action::TrimSpaces, "\n  a   b\u{a0} c  \n\n\n\nd\n\n", "a b c\n\nd\n");
        assert_eq!(run(Action::TrimSpaces, "a\t\tb\n\tc"), None, "a table's columns stay");
    }

    #[test]
    fn duplicate_lines() {
        is(Action::UniqueLines, "b\na\n\nb  \na\n\nc", "b\na\n\n\nc");
        assert_eq!(run(Action::UniqueLines, "a\nA"), None);
    }

    #[test]
    fn json_keeps_its_order_numbers_and_strings() {
        is(
            Action::TidyJson,
            r#" {"b":1.10,"a":[1,2,{}],"long":12345678901234567890123,"s":"a: {b,  \"c\"}\\","e":[ ]} "#,
            "{\n  \"b\": 1.10,\n  \"a\": [\n    1,\n    2,\n    {}\n  ],\n  \"long\": 12345678901234567890123,\n  \"s\": \"a: {b,  \\\"c\\\"}\\\\\",\n  \"e\": []\n}",
        );
        for not in ["{\"a\":1", "{a:1}", "\"text\"", "12", "[1,]", ""] {
            assert_eq!(run(Action::TidyJson, not), None, "{not}");
        }
        let tidy = run(Action::TidyJson, "[1,2]").unwrap();
        assert_eq!(run(Action::TidyJson, &tidy), None, "tidy already");
    }

    #[test]
    fn dates_count_right() {
        for days in (-200_000..200_000).step_by(37) {
            let (y, m, d) = date_from_days(days);
            assert_eq!(days_from_date(y, m, d), days);
        }
        assert_eq!(date_from_days(0), (1970, 1, 1));
        assert_eq!(date_from_days(11_016), (2000, 2, 29));
    }

    #[test]
    fn timestamps_both_ways() {
        is(Action::Timestamp, "1766534400", "2025-12-24 08:00:00 +08:00");
        is(Action::Timestamp, " 1766534400123\n", "2025-12-24 08:00:00.123 +08:00");
        is(Action::Timestamp, "1766534400000001", "2025-12-24 08:00:00.000001 +08:00");
        assert_eq!(Action::Timestamp.apply("1766534400", &kl).unwrap().note.as_deref(), Some("2025-12-24 00:00:00 in UTC"));
        for same in ["2025-12-24 08:00", "2025-12-24T08:00:00", "2025/12/24 08:00:00 +08:00", "2025-12-24T00:00:00Z", "2025-12-23 19:00 -0500"] {
            is(Action::Timestamp, same, "1766534400");
        }
        is(Action::Timestamp, "2025-12-24T00:00:00.5Z", "1766534400500");
        is(Action::Timestamp, "2025-12-24", "1766505600");
        for not in ["12345", "2025-02-30", "2025-13-01", "2025-12-24 25:00", "2025-12-24 08:00 soon", "24/12/2025", "", "2025-1é-01"] {
            assert_eq!(run(Action::Timestamp, not), None, "{not}");
        }
    }

    #[test]
    fn a_date_uses_the_offset_of_its_own_day() {
        // Clocks go forward an hour at 1,000,000 (UTC).
        let zone = |utc: i64| if utc < 1_000_000 { 0 } else { 3600 };
        let there_and_back = |utc: i64| {
            let date = date_time(utc + zone(utc));
            Action::Timestamp.apply(&date, &zone).unwrap().text
        };
        assert_eq!(there_and_back(999_999), "999999");
        assert_eq!(there_and_back(1_000_000), "1000000");
        assert_eq!(there_and_back(5_000_000), "5000000");
    }

    #[test]
    fn link_tracking() {
        is(Action::CleanLinks, "https://a.com/p?utm_source=x&id=7&fbclid=abc#top", "https://a.com/p?id=7#top");
        is(Action::CleanLinks, "See https://a.com/?UTM_Medium=mail. Then (http://b.com/x?gclid=1), ok?", "See https://a.com/. Then (http://b.com/x), ok?");
        is(Action::CleanLinks, "https://youtu.be/abc?si=xyz&t=30", "https://youtu.be/abc?t=30");
        is(Action::CleanLinks, "https://x.com/u/status/1?s=20&t=q", "https://x.com/u/status/1");
        is(Action::CleanLinks, "看这个https://m.youtube.com/watch?v=a&si=b，谢谢", "看这个https://m.youtube.com/watch?v=a，谢谢");
        is(Action::CleanLinks, "https://www.amazon.com/dp/B0?ref_=x&pd_rd_w=1&th=1", "https://www.amazon.com/dp/B0?th=1");
        for same in ["https://shop.com/?s=shoes&t=1&si=2&ref=home", "https://notx.com/?s=1", "https://a.com/?q=a%20b&&x", "http is a protocol", "utm_source=x"] {
            assert_eq!(run(Action::CleanLinks, same), None, "{same}");
        }
    }

    #[test]
    fn adding_up() {
        is(Action::Sum, "1,200.00\n3,480.50\n915.00", "5,595.50");
        is(Action::Sum, "0.1 0.2", "0.3");
        is(Action::Sum, "RM12.00 and -$2 and (3.50)", "6.50");
        is(Action::Sum, "1,2,3", "6");
        is(Action::Sum, "1+2+3", "6");
        is(Action::Sum, "-5\n2", "-3");
        is(Action::Sum, "0.000000000000000001 1", "1.000000000000000001");
        is(Action::Sum, "1. Milk 3.50\n2. Bread 4.20", "7.70");
        is(Action::Sum, "INV-1041\tAcme\t1,200.00\nINV-1042\tBolt\t800.00\n2026-12-24 10:30 007", "2,000.00");
        assert_eq!(run(Action::Sum, "just 5"), None);
        assert_eq!(run(Action::Sum, "170141183460469231731687303715884105727 1"), None, "too big to add up exactly");
        let o = Action::Sum.apply("5 -2 1.5", &kl).unwrap();
        assert!(o.copy_only && o.fits);
        assert_eq!(o.note.as_deref(), Some("3 numbers: 5 - 2 + 1.5"));
        assert!(!Action::Sum.apply("we sold 5 apples and 6 pears on the first day", &kl).unwrap().fits);
    }

    #[test]
    fn what_fits_comes_first_and_what_does_nothing_last() {
        let order = |text: &str| entries(text, &kl).into_iter().map(|e| e.action).collect::<Vec<_>>();
        assert_eq!(order(r#"{"a":1}"#)[0], Action::TidyJson);
        assert_eq!(order("1766534400")[0], Action::Timestamp);
        assert_eq!(order("10\n20\n30")[0], Action::Sum);
        let plain = entries("Hello there", &kl);
        assert_eq!(plain[..4].iter().map(|e| e.action).collect::<Vec<_>>(), [Action::Search, Action::Upper, Action::Lower, Action::Title]);
        assert!(plain[4..].iter().all(|e| e.outcome.is_none()));
        assert_eq!(plain.len(), Action::ALL.len());
    }

    #[test]
    fn searches_for_the_first_line() {
        let term = |text: &str| Action::Search.apply(text, &kl).map(|o| o.text);
        assert_eq!(term("INV-1041").as_deref(), Some("INV-1041"), "all of the text");
        assert_eq!(term("\n\n  Acme Ltd,  \nsecond line").as_deref(), Some("Acme Ltd"));
        assert_eq!(term("...").as_deref(), Some("..."), "nothing but full stops");
        assert_eq!(term(" \n\t"), None);
        assert_eq!(term(&"é".repeat(5_000)).unwrap().chars().count(), MAX_SEARCH);
    }

    #[test]
    fn found_by_other_words() {
        let found = |q: &str| Action::ALL.into_iter().filter(|a| a.matches(q)).collect::<Vec<_>>();
        assert_eq!(found("pretty json"), [Action::TidyJson]);
        assert_eq!(found("TOTAL"), [Action::Sum]);
        assert_eq!(found("utm"), [Action::CleanLinks]);
        assert_eq!(found("").len(), Action::ALL.len());
        assert!(found("nonsense").is_empty());
    }

    #[test]
    fn line_ends_for_windows() {
        assert_eq!(normalized("a\r\nb\rc\n"), "a\nb\nc\n");
        assert_eq!(for_clipboard("a\nb\r\nc"), "a\r\nb\r\nc");
    }
}
