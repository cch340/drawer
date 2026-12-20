//! Formatted snippets and pictures. A formatted snippet's text is Markdown; it's pasted as
//! HTML (which Word, Outlook, Gmail and most editors take) with a plain-text copy for apps
//! that don't. `{image:C:\path\picture.png}` puts a picture in: alone in a snippet it's
//! pasted as a picture (chat apps take that), and in formatted text as an `<img>`.
//!
//! The Markdown that's understood: blank lines between paragraphs, `# `/`## `/`### `
//! headings, `- ` or `* ` lists, `1. ` numbered lists, `**bold**`, `*italic*` or `_italic_`,
//! `` `code` ``, `~~struck~~` and `[text](https://…)` links.

use std::path::PathBuf;

/// Stands for where `{cursor}` was, while the text is turned into HTML and plain text.
pub const CURSOR_MARK: char = '\u{E000}';

/// The picture a snippet's text is, if it's nothing but one `{image:…}`.
pub fn only_image(text: &str) -> Option<PathBuf> {
    let inner = text.trim().strip_prefix('{')?.strip_suffix('}')?;
    let (name, path) = inner.split_once(':')?;
    (name.trim().eq_ignore_ascii_case("image") && !path.contains(['{', '}'])).then(|| PathBuf::from(path.trim()))
}

/// Whether the text has a picture in it.
pub fn has_image(text: &str) -> bool {
    text.to_ascii_lowercase().contains("{image:")
}

/// One piece of a line: text, or a picture.
enum Piece<'a> {
    Text(&'a str),
    Image(&'a str),
}

fn pieces(line: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(i) = rest.to_ascii_lowercase().find("{image:") {
        let Some(end) = rest[i..].find('}') else { break };
        if i > 0 {
            out.push(Piece::Text(&rest[..i]));
        }
        out.push(Piece::Image(rest[i + 7..i + end].trim()));
        rest = &rest[i + end + 1..];
    }
    if !rest.is_empty() {
        out.push(Piece::Text(rest));
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A `file:///` address for a picture on disk.
fn file_url(path: &str) -> String {
    format!("file:///{}", path.replace('\\', "/").replace(' ', "%20"))
}

/// Inline Markdown in `text`, as HTML (`html`) or plain text.
fn inline(text: &str, html: bool) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    // Markers open now, so each closes in turn.
    let mut open: Vec<&str> = Vec::new();
    let toggle = |out: &mut String, marker: &'static str, tag: &str, open: &mut Vec<&str>| {
        if open.last() == Some(&marker) {
            open.pop();
            if html {
                out.push_str(&format!("</{tag}>"));
            }
        } else {
            open.push(marker);
            if html {
                out.push_str(&format!("<{tag}>"));
            }
        }
    };
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let at_word_edge = |j: usize| j == 0 || !chars[j - 1].is_alphanumeric();
        match c {
            '\\' if next.is_some_and(|n| "*_`~[]()\\#".contains(n)) => {
                out.push_str(&if html { escape(&next.unwrap_or(' ').to_string()) } else { next.unwrap_or(' ').to_string() });
                i += 2;
                continue;
            }
            '*' if next == Some('*') => {
                toggle(&mut out, "**", "b", &mut open);
                i += 2;
                continue;
            }
            '~' if next == Some('~') => {
                toggle(&mut out, "~~", "s", &mut open);
                i += 2;
                continue;
            }
            '*' => {
                toggle(&mut out, "*", "i", &mut open);
                i += 1;
                continue;
            }
            '_' if open.last() == Some(&"_") || at_word_edge(i) => {
                toggle(&mut out, "_", "i", &mut open);
                i += 1;
                continue;
            }
            '`' => {
                let end = chars[i + 1..].iter().position(|x| *x == '`');
                if let Some(end) = end {
                    let code: String = chars[i + 1..i + 1 + end].iter().collect();
                    out.push_str(&if html { format!("<code>{}</code>", escape(&code)) } else { code });
                    i += end + 2;
                    continue;
                }
            }
            '[' => {
                let rest: String = chars[i..].iter().collect();
                if let Some(close) = rest.find("](")
                    && let Some(end) = rest[close..].find(')')
                {
                    let label = &rest[1..close];
                    let url = &rest[close + 2..close + end];
                    if !label.contains('\n') && !url.contains(char::is_whitespace) {
                        out.push_str(&if html { format!("<a href=\"{}\">{}</a>", escape(url), inline(label, true)) } else { format!("{} ({url})", inline(label, false)) });
                        i += rest[..close + end + 1].chars().count();
                        continue;
                    }
                }
            }
            _ => {}
        }
        if html {
            out.push_str(&escape(&c.to_string()));
        } else {
            out.push(c);
        }
        i += 1;
    }
    // Markers never closed were meant as characters.
    if html {
        for marker in open.iter().rev() {
            let tag = match *marker {
                "**" => "b",
                "~~" => "s",
                _ => "i",
            };
            out.push_str(&format!("</{tag}>"));
        }
    }
    out
}

/// A line's text and pictures.
fn line_html(line: &str) -> String {
    pieces(line)
        .into_iter()
        .map(|p| match p {
            Piece::Text(t) => inline(t, true),
            Piece::Image(path) => format!("<img src=\"{}\">", escape(&file_url(path))),
        })
        .collect()
}

fn line_plain(line: &str) -> String {
    pieces(line)
        .into_iter()
        .filter_map(|p| match p {
            Piece::Text(t) => Some(inline(t, false)),
            Piece::Image(_) => None,
        })
        .collect()
}

/// What kind of block a line starts.
enum Line<'a> {
    Blank,
    Heading(usize, &'a str),
    Bullet(&'a str),
    Numbered(&'a str),
    Text(&'a str),
}

fn classify(line: &str) -> Line<'_> {
    let t = line.trim_start();
    if t.trim().is_empty() {
        return Line::Blank;
    }
    let hashes = t.chars().take_while(|c| *c == '#').count();
    if (1..=3).contains(&hashes) && t[hashes..].starts_with(' ') {
        return Line::Heading(hashes, t[hashes..].trim());
    }
    if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        return Line::Bullet(rest);
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && t[digits..].starts_with(". ") {
        return Line::Numbered(&t[digits + 2..]);
    }
    Line::Text(line)
}

/// Markdown as an HTML fragment.
pub fn to_html(markdown: &str) -> String {
    let mut out = String::new();
    let mut list: Option<&str> = None;
    let mut paragraph: Vec<String> = Vec::new();
    let flush = |out: &mut String, paragraph: &mut Vec<String>| {
        if !paragraph.is_empty() {
            out.push_str(&format!("<p>{}</p>", paragraph.join("<br>")));
            paragraph.clear();
        }
    };
    for line in markdown.lines() {
        let kind = classify(line);
        let wanted = match kind {
            Line::Bullet(_) => Some("ul"),
            Line::Numbered(_) => Some("ol"),
            _ => None,
        };
        if list != wanted {
            if let Some(tag) = list {
                out.push_str(&format!("</{tag}>"));
            }
            if let Some(tag) = wanted {
                flush(&mut out, &mut paragraph);
                out.push_str(&format!("<{tag}>"));
            }
            list = wanted;
        }
        match kind {
            Line::Blank => flush(&mut out, &mut paragraph),
            Line::Heading(level, text) => {
                flush(&mut out, &mut paragraph);
                out.push_str(&format!("<h{level}>{}</h{level}>", line_html(text)));
            }
            Line::Bullet(text) | Line::Numbered(text) => out.push_str(&format!("<li>{}</li>", line_html(text))),
            Line::Text(text) => paragraph.push(line_html(text)),
        }
    }
    flush(&mut out, &mut paragraph);
    if let Some(tag) = list {
        out.push_str(&format!("</{tag}>"));
    }
    out
}

/// Markdown as plain text: markers gone, links as "text (address)", bullets as "•".
pub fn to_plain(markdown: &str) -> String {
    let mut number = 0;
    markdown
        .lines()
        .map(|line| match classify(line) {
            Line::Blank => {
                number = 0;
                String::new()
            }
            Line::Heading(_, text) => line_plain(text),
            Line::Bullet(text) => format!("• {}", line_plain(text)),
            Line::Numbered(text) => {
                number += 1;
                format!("{number}. {}", line_plain(text))
            }
            Line::Text(text) => line_plain(text),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Plain text (with pictures) as an HTML fragment: line breaks kept, nothing else read.
pub fn plain_to_html(text: &str) -> String {
    text.lines().map(line_html_plain).collect::<Vec<_>>().join("<br>")
}

fn line_html_plain(line: &str) -> String {
    pieces(line)
        .into_iter()
        .map(|p| match p {
            Piece::Text(t) => escape(t),
            Piece::Image(path) => format!("<img src=\"{}\">", escape(&file_url(path))),
        })
        .collect()
}

/// Plain text without its pictures.
pub fn strip_images(text: &str) -> String {
    text.lines().map(|l| pieces(l).into_iter().filter_map(|p| if let Piece::Text(t) = p { Some(t) } else { None }).collect::<String>()).collect::<Vec<_>>().join("\n")
}

/// An HTML fragment in the clipboard's "HTML Format": a header giving where the document and
/// the fragment start and end, in bytes.
pub fn cf_html(fragment: &str) -> Vec<u8> {
    const HEADER: &str = "Version:0.9\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:0000000000\r\nEndFragment:0000000000\r\n";
    let before = "<html><body><!--StartFragment-->";
    let after = "<!--EndFragment--></body></html>";
    let start_html = HEADER.len();
    let start_fragment = start_html + before.len();
    let end_fragment = start_fragment + fragment.len();
    let end_html = end_fragment + after.len();
    let header = format!("Version:0.9\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start_fragment:010}\r\nEndFragment:{end_fragment:010}\r\n");
    format!("{header}{before}{fragment}{after}").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_becomes_html_and_plain_text() {
        let md = "# Hi *there*\nThanks for **your order** — see [the page](https://x.com/a?b=1&c).\nLine two\n\n- one\n- `two <b>`\n1. first\n2. second\nA_b_c and _it_ ~~old~~";
        let html = to_html(md);
        assert!(html.starts_with("<h1>Hi <i>there</i></h1><p>Thanks for <b>your order</b> — see <a href=\"https://x.com/a?b=1&amp;c\">the page</a>.<br>Line two</p>"), "{html}");
        assert!(html.contains("<ul><li>one</li><li><code>two &lt;b&gt;</code></li></ul><ol><li>first</li><li>second</li></ol>"), "{html}");
        assert!(html.ends_with("<p>A_b_c and <i>it</i> <s>old</s></p>"), "an underscore inside a word stays: {html}");
        let plain = to_plain(md);
        assert_eq!(plain, "Hi there\nThanks for your order — see the page (https://x.com/a?b=1&c).\nLine two\n\n• one\n• two <b>\n1. first\n2. second\nA_b_c and it old");
        assert_eq!(to_html("**open"), "<p><b>open</b></p>", "a marker left open is closed");
        assert_eq!(to_plain(r"2 \* 3"), "2 * 3");
    }

    #[test]
    fn pictures_alone_or_in_text() {
        assert_eq!(only_image("  {image: C:\\pics\\logo.png }\n"), Some(PathBuf::from("C:\\pics\\logo.png")));
        assert_eq!(only_image("Hi {image:C:\\a.png}"), None);
        assert!(has_image("x {Image:a.png}"));
        assert_eq!(to_html("Logo: {image:C:\\My Pics\\a.png}"), "<p>Logo: <img src=\"file:///C:/My%20Pics/a.png\"></p>");
        assert_eq!(to_plain("Logo: {image:a.png} end"), "Logo:  end");
        assert_eq!(plain_to_html("a < b\n{image:x.png}"), "a &lt; b<br><img src=\"file:///x.png\">");
        assert_eq!(strip_images("a {image:x.png}b\nc"), "a b\nc");
    }

    #[test]
    fn the_html_format_header_points_at_the_fragment() {
        let bytes = cf_html("<b>é</b>");
        let text = String::from_utf8(bytes.clone()).unwrap();
        let field = |name: &str| text.split(&format!("{name}:")).nth(1).unwrap()[..10].parse::<usize>().unwrap();
        assert_eq!(&bytes[field("StartFragment")..field("EndFragment")], "<b>é</b>".as_bytes(), "offsets count bytes");
        assert!(text[field("StartHTML")..field("EndHTML")].starts_with("<html>") && text.ends_with("</html>"));
    }
}
