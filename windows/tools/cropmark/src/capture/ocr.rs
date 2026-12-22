//! Copy Text: Windows' built-in OCR in English and Simplified Chinese, plus QR codes.
//! Blocking; call it from a worker thread.

use image::RgbaImage;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct TextResult {
    pub text: String,
    pub codes: Vec<String>,
}

pub fn recognize(image: &RgbaImage) -> TextResult {
    // Each language runs its own engine on its own thread; QR reading runs alongside.
    let (en, zh, codes) = std::thread::scope(|s| {
        let en = s.spawn(|| read_text(image, "en-US"));
        let zh = s.spawn(|| read_text(image, "zh-Hans-CN"));
        let codes = super::qr::read_codes(image);
        (en.join().ok().flatten(), zh.join().ok().flatten(), codes)
    });
    TextResult { text: super::reading_order::choose(en, zh), codes }
}

/// The words in `image` (one row of a table), with where each is: English or Chinese,
/// whichever reads more of it. Blocking; call it from a worker thread.
pub fn recognize_words(image: &RgbaImage) -> Vec<crate::split::Word> {
    let (en, zh) = std::thread::scope(|s| {
        let en = s.spawn(|| read_words(image, "en-US"));
        let zh = s.spawn(|| read_words(image, "zh-Hans-CN"));
        (en.join().ok().flatten().unwrap_or_default(), zh.join().ok().flatten().unwrap_or_default())
    });
    let text = |words: &[crate::split::Word]| words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
    let zh_text = text(&zh);
    if super::reading_order::cjk_ratio(&zh_text) > 0.2 { zh } else { en }
}

fn read_words(image: &RgbaImage, language: &str) -> Option<Vec<crate::split::Word>> {
    let lines = recognize_lines(image, language)?;
    Some(
        lines
            .into_iter()
            .flat_map(|(_, words)| words)
            .map(|(rect, text)| crate::split::Word { left: rect.min.x, right: rect.max.x, text: super::reading_order::join_cjk(&text) })
            .collect(),
    )
}

/// The text one OCR language finds, arranged in reading order. `None` when that language
/// isn't installed or recognition fails.
fn read_text(image: &RgbaImage, language: &str) -> Option<String> {
    use super::reading_order::{Piece, arrange, join_cjk};
    let mut pieces = Vec::new();
    for (text, words) in recognize_lines(image, language)? {
        let text = join_cjk(&text);
        let rect = words.iter().map(|(r, _)| *r).reduce(|a, b| a.union(b));
        if let Some(rect) = rect
            && !text.trim().is_empty()
        {
            pieces.push(Piece { rect, text });
        }
    }
    Some(arrange(pieces))
}

/// How much larger pictures are made before reading. The engine misreads small text: at a normal
/// web page's size it took "f9" for "Æ" and "59" for "sg" in a narrow font. Measured on real
/// table rows and drawn text of 11 to 48 px, 1.5 reads small text far better, and large text
/// about as well as before; 2 and 3 split more words and take longer.
const ENLARGE: f32 = 1.5;

/// The engine finds nothing at all in a picture under 40 px high (one row of a spreadsheet);
/// smaller ones get a margin up to this.
const MIN_SIDE: u32 = 64;

/// `image` with a margin at the right and bottom, up to `MIN_SIDE` each way, in the color most
/// of it has.
fn with_margin(image: &RgbaImage) -> RgbaImage {
    let mut counts = std::collections::HashMap::new();
    for p in image.pixels() {
        *counts.entry(*p).or_insert(0u32) += 1;
    }
    let background = counts.into_iter().max_by_key(|&(_, n)| n).map_or(image::Rgba([255; 4]), |(p, _)| p);
    let mut out = RgbaImage::from_pixel(image.width().max(MIN_SIDE), image.height().max(MIN_SIDE), background);
    image::imageops::replace(&mut out, image, 0, 0);
    out
}

/// A word with its rect (image pixels).
type Piece = (egui::Rect, String);

/// Each line one OCR language finds: its text, and its words.
type Line = (String, Vec<Piece>);

fn recognize_lines(image: &RgbaImage, language: &str) -> Option<Vec<Line>> {
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Security::Cryptography::CryptographicBuffer;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::HSTRING;

    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED); // already initialized is fine
    }
    let language = Language::CreateLanguage(&HSTRING::from(language)).ok()?;
    if !OcrEngine::IsLanguageSupported(&language).ok()? {
        return None;
    }
    let engine = OcrEngine::TryCreateFromLanguage(&language).ok()?;

    // Enlarged, up to what the engine accepts (larger images are scaled down to it); rects are
    // scaled back.
    let max = OcrEngine::MaxImageDimension().unwrap_or(4096);
    let (w, h) = image.dimensions();
    let factor = (max as f32 / w.max(h) as f32).min(ENLARGE);
    let (resized, padded);
    let mut source = image;
    if factor != 1.0 {
        let (sw, sh) = (((w as f32 * factor) as u32).max(1), ((h as f32 * factor) as u32).max(1));
        resized = image::imageops::resize(image, sw, sh, if factor > 1.0 { image::imageops::FilterType::CatmullRom } else { image::imageops::FilterType::Triangle });
        source = &resized;
    }
    if source.width().min(source.height()) < MIN_SIDE {
        padded = with_margin(source);
        source = &padded;
    }
    let mut bgra = source.as_raw().clone();
    for p in bgra.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    let buffer = CryptographicBuffer::CreateFromByteArray(&bgra).ok()?;
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        source.width() as i32,
        source.height() as i32,
        BitmapAlphaMode::Premultiplied,
    )
    .ok()?;
    let result = engine.RecognizeAsync(&bitmap).ok()?.join().ok()?;
    let mut lines: Vec<Vec<Piece>> = Vec::new();
    for line in result.Lines().ok()? {
        let mut words = Vec::new();
        for word in line.Words().ok()? {
            if let Ok(r) = word.BoundingRect() {
                let rect = egui::Rect::from_min_size(egui::pos2(r.X / factor, r.Y / factor), egui::vec2(r.Width / factor, r.Height / factor));
                words.push((rect, digits_in_numbers(&word.Text().map(|t| t.to_string()).unwrap_or_default())));
            }
        }
        lines.push(words);
    }
    join_shortened_hex(&mut lines);
    Some(lines.into_iter().map(|words| (words.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>().join(" "), words)).collect())
}

/// Puts a shortened hash or address back together: the engine sometimes splits "0x7b30...cd62e8"
/// at its dots, even into two lines. A `0x` word is joined with the hex just right of it when
/// there are dots between them.
fn join_shortened_hex(lines: &mut Vec<Vec<Piece>>) {
    let is_dot = |c: char| c == '.' || c == '…';
    let hex = |s: &str| s.chars().count() >= 4 && s.chars().all(|c| hex_digit(c).is_some());
    let is_head = |s: &str| s.strip_prefix("0x").or(s.strip_prefix("0X")).is_some_and(|rest| hex(rest.trim_end_matches(is_dot)));
    let is_tail = |s: &str| hex(s.trim_start_matches(is_dot));
    for l in 0..lines.len() {
        for w in 0..lines[l].len() {
            let (a, head) = lines[l][w].clone();
            if !is_head(&head) {
                continue;
            }
            let follows = |(b, tail): &Piece| {
                let gap = b.min.x - a.max.x;
                let shared = a.max.y.min(b.max.y) - a.min.y.max(b.min.y);
                is_tail(tail) && (head.ends_with(is_dot) || tail.starts_with(is_dot)) && gap.abs() < a.height() && shared > a.height().min(b.height()) * 0.5
            };
            let found = lines.iter().enumerate().find_map(|(l2, words)| words.iter().position(&follows).map(|w2| (l2, w2)));
            if let Some((l2, w2)) = found {
                let (b, tail) = lines[l2][w2].clone();
                lines[l][w] = (a.union(b), digits_in_numbers(&format!("{head}{tail}")));
                lines[l2][w2].1.clear();
            }
        }
    }
    for words in lines.iter_mut() {
        words.retain(|(_, text)| !text.is_empty());
    }
    lines.retain(|words| !words.is_empty());
}

/// The hex digit `c` is, or that the engine took for it: hex has no O, l, I, g, q, s or z.
fn hex_digit(c: char) -> Option<char> {
    match c {
        'O' | 'o' => Some('0'),
        'l' | 'I' => Some('1'),
        'z' | 'Z' => Some('2'),
        's' | 'S' => Some('5'),
        'g' | 'q' => Some('9'),
        c => c.is_ascii_hexdigit().then_some(c),
    }
}

/// The engine reads digits in numbers as letters like them ("OxOf7a…", "0xgb0c", "2O26"). In a
/// word that is plainly a number, those are digits: a hex word starting `0x` (see [`hex_digit`]),
/// or one made only of digits, O and number punctuation with at least one digit. Other words
/// are left alone.
pub(crate) fn digits_in_numbers(word: &str) -> String {
    let is_o = |c: char| c == 'O' || c == 'o';
    let mut chars = word.chars();
    if let (Some(first), Some(x @ ('x' | 'X'))) = (chars.next(), chars.next())
        && (first == '0' || is_o(first))
    {
        let rest = chars.as_str();
        let plain = |c: char| c.is_ascii_hexdigit() || is_o(c) || c == '.' || c == '…';
        // Letters other than O need a real digit beside them, so a name ("Oxlade") stays.
        let sure = if rest.chars().all(plain) { rest.chars().any(|c| c.is_ascii_hexdigit()) } else { rest.chars().any(|c| c.is_ascii_digit()) };
        let digits: Option<String> = rest.chars().map(|c| if c == '.' || c == '…' { Some(c) } else { hex_digit(c) }).collect();
        return match digits {
            Some(digits) if sure => format!("0{x}{digits}"),
            _ => word.to_string(),
        };
    }
    let numberish = |c: char| c.is_ascii_digit() || is_o(c) || ".,:/-+%".contains(c);
    if word.chars().any(|c| c.is_ascii_digit()) && word.chars().all(numberish) {
        return word.replace(['O', 'o'], "0");
    }
    word.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::model::{Annotation, Shape};
    use crate::annotations::render::Renderer;
    use crate::annotations::text::Fonts;
    use egui::{Color32, pos2};
    use image::Rgba;

    fn white(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]))
    }

    /// Black text on white, drawn with the annotation renderer.
    fn text_image(text: &str, size: f32) -> RgbaImage {
        let width = Fonts::shared().measure(text, size, crate::annotations::text::Weight::Semibold).x as u32 + 80;
        let a = Annotation { shape: Shape::Text { text: text.into(), at: pos2(40., 30.) }, color: Color32::BLACK, line_width: 3.0, font_size: size };
        Renderer::new(white(width, (size * 2.5) as u32)).export(&[a], None, Fonts::shared())
    }

    #[test]
    fn reads_english() {
        let r = recognize(&text_image("Hello Cropmark 2026", 48.0));
        assert!(r.text.contains("Hello Cropmark 2026"), "{:?}", r.text);
    }

    #[test]
    fn reads_chinese() {
        let r = recognize(&text_image("你好世界", 48.0));
        assert!(r.text.contains("你好世界"), "{:?}", r.text);
    }

    #[test]
    fn words_come_with_their_place() {
        let words = recognize_words(&text_image("Acme invoice 1042", 48.0));
        let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["Acme", "invoice", "1042"], "{words:?}");
        assert!(words.windows(2).all(|p| p[0].right <= p[1].left + 1.0), "left to right: {words:?}");
    }

    #[test]
    fn finds_qr_codes_too() {
        let r = recognize(&crate::capture::qr::tests::qr_image("cropmark"));
        assert_eq!(r.codes, vec!["cropmark".to_string()]);
    }

    #[test]
    fn zeros_in_numbers_are_zeros() {
        let hash = "0x0f7a2749acc200cbc7a41921a6ba5e859138f0c57eab6d18d170d069e02e34fd";
        assert_eq!(digits_in_numbers(&hash.replace('0', "O")), hash);
        assert_eq!(digits_in_numbers("OxOf7a27...2e34fd"), "0x0f7a27...2e34fd");
        assert_eq!(digits_in_numbers("oXo1"), "0X01");
        assert_eq!(digits_in_numbers("2O26/12/15"), "2026/12/15");
        assert_eq!(digits_in_numbers("1O42"), "1042");
        assert_eq!(digits_in_numbers("47,74O.5O"), "47,740.50");
        // Hex has none of these letters.
        assert_eq!(digits_in_numbers("Oxgb0cd8...6ee8a2"), "0x9b0cd8...6ee8a2");
        assert_eq!(digits_in_numbers("Oxsgab1c...27046b"), "0x59ab1c...27046b");
        assert_eq!(digits_in_numbers("Oxlbbc3d."), "0x1bbc3d.");
        // Words, and things that only look a little like numbers, stay as read.
        for word in ["OK", "Order", "O", "Ox", "Oxford", "Oxlade", "0xZZ", "A12-O53", "To", "From", "Finalized", "", "·"] {
            assert_eq!(digits_in_numbers(word), word);
        }
    }

    #[test]
    fn a_hash_split_at_its_dots_is_put_back_together() {
        let word = |x: f32, y: f32, w: f32, text: &str| (egui::Rect::from_min_size(pos2(x, y), egui::vec2(w, 13.0)), text.to_string());
        let join = |mut lines: Vec<Vec<Piece>>| {
            join_shortened_hex(&mut lines);
            lines.iter().map(|l| l.iter().map(|w| w.1.clone()).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        // In one line, and with the end in a line of its own.
        assert_eq!(join(vec![vec![word(20., 20., 80., "0x7b3041.."), word(104., 20., 50., ".cd62e8"), word(320., 20., 80., "2026/12/20")]]), [vec!["0x7b3041...cd62e8", "2026/12/20"]]);
        assert_eq!(join(vec![vec![word(20., 20., 80., "0x2c4145...")], vec![word(30., 50., 60., "Finalized")], vec![word(104., 21., 50., "ab7dOf")]]), [["0x2c4145...ab7d0f"], ["Finalized"]]);
        // Not without dots, across a gap, from another line, or with a word that isn't hex.
        for (a, b) in [
            (word(20., 20., 80., "0x7b3041"), word(104., 20., 50., "cd62e8")),
            (word(20., 20., 80., "0x7b3041..."), word(160., 20., 50., "cd62e8")),
            (word(20., 20., 80., "0x7b3041..."), word(104., 50., 50., "cd62e8")),
            (word(20., 20., 80., "0x7b3041..."), word(104., 20., 50., "transfer")),
            (word(20., 20., 80., "wait..."), word(104., 20., 50., "decade")),
        ] {
            assert_eq!(join(vec![vec![a.clone(), b.clone()]]), [[a.1, b.1]]);
        }
    }

    /// One row of a spreadsheet: small text in a picture the engine alone reads nothing in.
    #[test]
    fn reads_a_short_row() {
        for height in [18, 24, 32, 39] {
            let at = pos2(20., 1.);
            let a = Annotation { shape: Shape::Text { text: "Invoice 48151623 Acme".into(), at }, color: Color32::BLACK, line_width: 3.0, font_size: 13.0 };
            let words = recognize_words(&Renderer::new(white(400, height)).export(&[a], None, Fonts::shared()));
            let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
            assert_eq!(texts, ["Invoice", "48151623", "Acme"], "{height} px: {words:?}");
            assert!((words[0].left - 20.0).abs() < 4.0, "in the picture's own pixels: {words:?}");
        }
    }

    #[test]
    fn blank_image_has_no_text() {
        let r = recognize(&white(400, 200));
        assert!(r.text.trim().is_empty() && r.codes.is_empty(), "{r:?}");
    }
}
