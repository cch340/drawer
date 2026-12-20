//! Turning a snippet's text into what's typed: its variables filled in.
//!
//! - `{date}`, `{time}`: now, in Windows' short date and time formats (Settings › Time &
//!   language › Region). `{date:dd MMM yyyy}`, `{time:HH:mm}` give a format of their own, in
//!   Windows' letters: `d dd ddd dddd`, `M MM MMM MMMM`, `yy yyyy`, `h hh H HH`, `mm`, `ss`,
//!   `tt` (AM/PM); text in single quotes is kept as it is.
//! - `{clipboard}`: the text on the clipboard.
//! - `{cursor}`: where the text cursor is left afterwards.
//! - `{{` and `}}` type a brace; anything else in braces is typed as it is.

use drawer_win::files::LocalTime;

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

/// `template` with its variables filled in. `clipboard` is asked only when it's used.
pub fn render(template: &str, now: &LocalTime, formats: &Formats, clipboard: &mut dyn FnMut() -> Option<String>) -> Rendered {
    let mut out = String::with_capacity(template.len());
    let mut cursor = None;
    let mut rest = template;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        if let Some(after) = tail.strip_prefix('}') {
            out.push('}');
            rest = after;
            continue;
        }
        let Some(end) = tail.find('}') else {
            out.push_str(tail);
            rest = "";
            break;
        };
        let inside = &tail[1..end];
        let (name, arg) = inside.split_once(':').map_or((inside, None), |(n, a)| (n, Some(a)));
        match name.trim().to_ascii_lowercase().as_str() {
            "date" => out.push_str(&format_time(arg.unwrap_or(&formats.date), now)),
            "time" => out.push_str(&format_time(arg.unwrap_or(&formats.time), now)),
            "clipboard" if arg.is_none() => out.push_str(&clipboard().unwrap_or_default()),
            "cursor" if arg.is_none() => {
                cursor.get_or_insert(out.len());
            }
            _ => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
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
        render(template, &NOW, &formats, &mut || Some("copied".into()))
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
        render("plain", &NOW, &Formats::default(), &mut || {
            asked = true;
            None
        });
        assert!(!asked, "the clipboard is read only when used");
    }

    #[test]
    fn hours_and_midnight() {
        let midnight = LocalTime { hour: 0, ..NOW };
        assert_eq!(format_time("h tt", &midnight), "12 AM");
        assert_eq!(format_time("HH t", &midnight), "00 A");
        assert_eq!(format_time("yyyy-MM-dd", &NOW), "2026-12-20");
    }
}
