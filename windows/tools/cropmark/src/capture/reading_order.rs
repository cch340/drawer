//! Turns OCR pieces into text in reading order, and picks between the English and Chinese
//! results. Port of the Mac `TextRecognizer.arrangeInReadingOrder`, with Chinese handling.

use egui::Rect;

#[derive(Clone, PartialEq, Debug)]
pub struct Piece {
    pub rect: Rect,
    pub text: String,
}

/// Pieces whose vertical centers are within half a line height form a line; lines go top to
/// bottom, pieces left to right, joined with two spaces.
pub fn arrange(mut pieces: Vec<Piece>) -> String {
    pieces.sort_by(|a, b| a.rect.center().y.total_cmp(&b.rect.center().y));
    let mut lines: Vec<Vec<Piece>> = Vec::new();
    for piece in pieces {
        let same_line = lines.last().and_then(|l| l.first()).is_some_and(|anchor| {
            (anchor.rect.center().y - piece.rect.center().y).abs() < anchor.rect.height().min(piece.rect.height()) * 0.5
        });
        match lines.last_mut() {
            Some(line) if same_line => line.push(piece),
            _ => lines.push(vec![piece]),
        }
    }
    lines
        .into_iter()
        .map(|mut line| {
            line.sort_by(|a, b| a.rect.min.x.total_cmp(&b.rect.min.x));
            line.into_iter().map(|p| p.text).collect::<Vec<_>>().join("  ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_ideograph(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x9FFF | 0xF900..=0xFAFF)
}

fn is_cjk(c: char) -> bool {
    is_ideograph(c) || matches!(c as u32, 0x3000..=0x303F | 0xFF00..=0xFFEF)
}

/// Removes spaces the Chinese engine puts between characters: any space whose neighbours are
/// both CJK characters or CJK punctuation.
pub fn join_cjk(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == ' ' {
            let before = chars[..i].iter().rev().find(|c| **c != ' ');
            let after = chars[i + 1..].iter().find(|c| **c != ' ');
            if before.is_some_and(|c| is_cjk(*c)) && after.is_some_and(|c| is_cjk(*c)) {
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// The share of non-space characters that are CJK ideographs.
pub fn cjk_ratio(text: &str) -> f32 {
    let (mut all, mut cjk) = (0u32, 0u32);
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        all += 1;
        if is_ideograph(c) {
            cjk += 1;
        }
    }
    if all == 0 { 0.0 } else { cjk as f32 / all as f32 }
}

/// The Chinese result when at least 10% of it is Chinese, otherwise the English one.
pub fn choose(english: Option<String>, chinese: Option<String>) -> String {
    match (english, chinese) {
        (_, Some(zh)) if cjk_ratio(&zh) >= 0.10 => zh,
        (Some(en), _) => en,
        (None, Some(zh)) => zh,
        (None, None) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn p(x: f32, y: f32, w: f32, h: f32, text: &str) -> Piece {
        Piece { rect: Rect::from_min_size(pos2(x, y), vec2(w, h)), text: text.into() }
    }

    #[test]
    fn same_line_joins_left_to_right_with_two_spaces() {
        assert_eq!(arrange(vec![p(200., 10., 80., 20., "world"), p(10., 12., 80., 20., "Hello")]), "Hello  world");
    }

    #[test]
    fn lines_go_top_to_bottom() {
        assert_eq!(arrange(vec![p(10., 60., 80., 20., "two"), p(10., 10., 80., 20., "one")]), "one\ntwo");
    }

    #[test]
    fn nothing_gives_empty_text() {
        assert_eq!(arrange(vec![]), "");
    }

    #[test]
    fn cjk_spaces_removed_latin_kept() {
        assert_eq!(join_cjk("你 好 ， 世 界 Hello World"), "你好，世界 Hello World");
    }

    #[test]
    fn ratio_counts_ideographs() {
        assert_eq!(cjk_ratio("你abcdefghi"), 0.1);
        assert_eq!(cjk_ratio(""), 0.0);
    }

    #[test]
    fn chinese_wins_at_ten_percent() {
        assert_eq!(choose(Some("abc".into()), Some("你abcdefghi".into())), "你abcdefghi");
        assert_eq!(choose(Some("Hello".into()), Some("He11o".into())), "Hello");
        assert_eq!(choose(None, Some("你好".into())), "你好");
        assert_eq!(choose(Some("Hi".into()), None), "Hi");
        assert_eq!(choose(None, None), "");
    }
}
