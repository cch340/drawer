//! What Clipmark keeps: clips of text, images or files, and what a piece of text looks like
//! (a link, an email address, a color…), for icons and `type:` filters.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Text,
    Image,
    Files,
}

impl Kind {
    pub fn code(self) -> i64 {
        match self {
            Kind::Text => 0,
            Kind::Image => 1,
            Kind::Files => 2,
        }
    }

    pub fn from_code(code: i64) -> Kind {
        match code {
            1 => Kind::Image,
            2 => Kind::Files,
            _ => Kind::Text,
        }
    }
}

/// One clip in the history (without its image, which is loaded when needed).
#[derive(Clone, PartialEq, Debug)]
pub struct Clip {
    pub id: i64,
    pub kind: Kind,
    /// The text; for files, their paths, one per line; for images, empty, or for a table row
    /// split by Cropmark, the row's text (columns separated by tabs).
    pub text: String,
    /// Image size in pixels (0 × 0 for text and files).
    pub width: u32,
    pub height: u32,
    /// The app it was copied from, for example `chrome.exe` (may be empty).
    pub source: String,
    /// Unix time in milliseconds: first copied, and last copied or pasted.
    pub created: i64,
    pub used: i64,
    pub uses: i64,
    pub pinned: bool,
    /// The text came with formatting (HTML or RTF), which Enter pastes and Shift+Enter leaves out.
    pub formatted: bool,
    /// The collection it belongs to (rows split by Cropmark), if any, and its place in it.
    pub collection: Option<i64>,
    pub position: i64,
}

impl Clip {
    pub fn files(&self) -> Vec<PathBuf> {
        if self.kind != Kind::Files {
            return Vec::new();
        }
        self.text.lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect()
    }

    pub fn text_kind(&self) -> TextKind {
        match self.kind {
            Kind::Text => TextKind::of(&self.text),
            _ => TextKind::Plain,
        }
    }

    /// The first non-blank line, trimmed and cut to `max` characters (with "…").
    pub fn title(&self, max: usize) -> String {
        match self.kind {
            Kind::Image if self.text.trim().is_empty() => format!("Image, {} × {}", self.width, self.height),
            Kind::Image => one_line(&self.text, max),
            Kind::Files => {
                let files = self.files();
                let first = files.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                match files.len() {
                    0 | 1 => first,
                    n => format!("{first} and {} more", n - 1),
                }
            }
            Kind::Text => one_line(&self.text, max),
        }
    }
}

/// The first non-blank line of `text`, trimmed and cut to `max` characters (with "…"); tabs
/// (between a row's columns) read as " · ".
pub fn one_line(text: &str, max: usize) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let line = line.split('\t').map(str::trim).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(" · ");
    if line.chars().count() > max {
        format!("{}…", line.chars().take(max.saturating_sub(1)).collect::<String>().trim_end())
    } else if line.is_empty() {
        "(blank)".into()
    } else {
        line
    }
}

/// A clip about to be added.
#[derive(Clone, PartialEq, Debug)]
pub struct NewClip {
    pub kind: Kind,
    pub text: String,
    /// PNG bytes for an image, and a small PNG for the list.
    pub image_png: Option<Vec<u8>>,
    pub thumb_png: Option<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub source: String,
    /// The text's formatted versions, as the app offered them (`HTML Format`, RTF).
    pub html: Option<Vec<u8>>,
    pub rtf: Option<Vec<u8>>,
}

impl NewClip {
    pub fn text(text: impl Into<String>, source: impl Into<String>) -> NewClip {
        NewClip { kind: Kind::Text, text: text.into(), image_png: None, thumb_png: None, width: 0, height: 0, source: source.into(), html: None, rtf: None }
    }

    pub fn files(files: &[PathBuf], source: impl Into<String>) -> NewClip {
        let text = files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
        NewClip { kind: Kind::Files, text, image_png: None, thumb_png: None, width: 0, height: 0, source: source.into(), html: None, rtf: None }
    }

    /// The same text with its formatted versions.
    pub fn with_formatting(mut self, html: Option<Vec<u8>>, rtf: Option<Vec<u8>>) -> NewClip {
        self.html = html.filter(|b| !b.is_empty());
        self.rtf = rtf.filter(|b| !b.is_empty());
        self
    }

    /// The same content copied again has the same hash, so it moves to the top instead of
    /// being added twice. Keyed SipHash-2-4 over the kind and the content (formatting aside):
    /// without the history's own `key`, the hashes in the file say nothing about what was
    /// copied. With thousands of clips a collision is vanishingly unlikely.
    #[expect(deprecated, reason = "std's SipHasher is the keyed SipHash-2-4 we want; nothing replaces it in std")]
    pub fn content_hash(&self, key: (u64, u64)) -> i64 {
        use std::hash::Hasher;
        let mut h = std::hash::SipHasher::new_with_keys(key.0, key.1);
        h.write(&[self.kind.code() as u8]);
        match self.kind {
            // Image files differ byte for byte between apps for the same pixels; the PNG is
            // good enough (the same app copying the same image gives the same bytes).
            Kind::Image => h.write(self.image_png.as_deref().unwrap_or_default()),
            _ => h.write(self.text.as_bytes()),
        }
        h.finish() as i64
    }
}
/// What a piece of text looks like, for its icon and `type:` filters.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TextKind {
    Plain,
    Link,
    Email,
    /// A `#rrggbb` (or `#rgb`) color, with its value.
    Color([u8; 3]),
    /// A path to a file or folder.
    Path,
}

impl TextKind {
    pub fn of(text: &str) -> TextKind {
        let t = text.trim();
        if t.is_empty() || t.contains('\n') {
            return TextKind::Plain;
        }
        if let Some(rgb) = parse_hex_color(t) {
            return TextKind::Color(rgb);
        }
        let lower = t.to_ascii_lowercase();
        if !t.contains(char::is_whitespace) {
            if ["http://", "https://", "ftp://", "mailto:", "www."].iter().any(|p| lower.starts_with(p)) {
                return TextKind::Link;
            }
            if let Some((user, domain)) = t.split_once('@')
                && !user.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !domain.contains('@')
            {
                return TextKind::Email;
            }
        }
        let bytes = t.as_bytes();
        let drive = bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/');
        if drive || t.starts_with(r"\\") || t.starts_with("%") && t[1..].contains("%\\") {
            return TextKind::Path;
        }
        TextKind::Plain
    }

    /// The name used by `type:` filters.
    pub fn filter_name(self) -> &'static str {
        match self {
            TextKind::Plain => "text",
            TextKind::Link => "link",
            TextKind::Email => "email",
            TextKind::Color(_) => "color",
            TextKind::Path => "path",
        }
    }
}

fn parse_hex_color(t: &str) -> Option<[u8; 3]> {
    let hex = t.strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = |s: &str| u8::from_str_radix(s, 16).ok();
    match hex.len() {
        6 => Some([v(&hex[0..2])?, v(&hex[2..4])?, v(&hex[4..6])?]),
        3 => {
            let d = |i: usize| v(&hex[i..i + 1]).map(|n| n * 17);
            Some([d(0)?, d(1)?, d(2)?])
        }
        _ => None,
    }
}

/// "just now", "5 min", "3 h", "yesterday", "4 days", or the date for older ones.
pub fn age(now_ms: i64, then_ms: i64) -> String {
    let s = (now_ms - then_ms).max(0) / 1000;
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min", s / 60),
        3600..=86_399 => format!("{} h", s / 3600),
        86_400..=172_799 => "yesterday".into(),
        _ if s < 30 * 86_400 => format!("{} days", s / 86_400),
        _ => format!("{} weeks", s / (7 * 86_400)),
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(kind: Kind, text: &str) -> Clip {
        Clip { id: 1, kind, text: text.into(), width: 0, height: 0, source: String::new(), created: 0, used: 0, uses: 0, pinned: false, formatted: false, collection: None, position: 0 }
    }

    #[test]
    fn text_kinds() {
        assert_eq!(TextKind::of("https://example.com/a?b=1"), TextKind::Link);
        assert_eq!(TextKind::of("  www.example.com "), TextKind::Link);
        assert_eq!(TextKind::of("someone@example.com"), TextKind::Email);
        assert_eq!(TextKind::of("#E0218A"), TextKind::Color([0xE0, 0x21, 0x8A]));
        assert_eq!(TextKind::of("#fff"), TextKind::Color([255, 255, 255]));
        assert_eq!(TextKind::of(r"C:\Users\me\file.txt"), TextKind::Path);
        assert_eq!(TextKind::of(r"\\server\share"), TextKind::Path);
        assert_eq!(TextKind::of("%APPDATA%\\Clipmark"), TextKind::Path);
        assert_eq!(TextKind::of("hello world"), TextKind::Plain);
        assert_eq!(TextKind::of("a@b"), TextKind::Plain, "no dot in the domain");
        assert_eq!(TextKind::of("#12345g"), TextKind::Plain);
        assert_eq!(TextKind::of("line one\nhttps://x.y"), TextKind::Plain, "only single lines");
    }

    #[test]
    fn titles() {
        assert_eq!(clip(Kind::Text, "\n\n   first line  \nsecond").title(40), "first line");
        assert_eq!(clip(Kind::Text, "abcdefghij").title(5), "abcd…");
        assert_eq!(clip(Kind::Text, "  \n ").title(10), "(blank)");
        assert_eq!(clip(Kind::Files, "C:\\a\\one.txt\nC:\\b\\two.txt\nC:\\c").title(40), "one.txt and 2 more");
        let mut img = clip(Kind::Image, "");
        (img.width, img.height) = (640, 480);
        assert_eq!(img.title(40), "Image, 640 × 480");
    }

    #[test]
    fn hashes_follow_content_and_kind() {
        let a = NewClip::text("hello", "a.exe");
        const K: (u64, u64) = (1, 2);
        assert_eq!(a.content_hash(K), NewClip::text("hello", "b.exe").content_hash(K), "the source doesn't matter");
        assert_ne!(a.content_hash(K), a.content_hash((3, 4)), "another history's key gives another hash");
        let formatted = NewClip::text("hello", "a.exe").with_formatting(Some(b"<b>hello</b>".to_vec()), None);
        assert_eq!(a.content_hash(K), formatted.content_hash(K), "formatting doesn't make it a new clip");
        assert_ne!(a.content_hash(K), NewClip::text("hello!", "a.exe").content_hash(K));
        let files = NewClip::files(&[PathBuf::from("hello")], "");
        assert_ne!(a.content_hash(K), files.content_hash(K), "same text, different kind");
    }

    #[test]
    fn files_round_trip_through_text() {
        let paths = [PathBuf::from(r"C:\a b\x.txt"), PathBuf::from(r"D:\y")];
        let new = NewClip::files(&paths, "explorer.exe");
        let c = Clip { kind: Kind::Files, text: new.text, ..clip(Kind::Files, "") };
        assert_eq!(c.files(), paths);
    }

    #[test]
    fn ages() {
        let m = 60_000;
        assert_eq!(age(10 * m, 10 * m - 5000), "just now");
        assert_eq!(age(100 * m, 95 * m), "5 min");
        assert_eq!(age(10 * 60 * m, 60 * m), "9 h");
        assert_eq!(age(36 * 60 * m, 0), "yesterday");
        assert_eq!(age(5 * 24 * 60 * m, 0), "5 days");
        assert_eq!(age(70 * 24 * 60 * m, 0), "10 weeks");
    }
}
