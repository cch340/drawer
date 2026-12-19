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

/// Each line one OCR language finds: its text, and each word with its rect (image pixels).
type Line = (String, Vec<(egui::Rect, String)>);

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

    // Large images are scaled down to what the engine accepts; rects are scaled back up.
    let max = OcrEngine::MaxImageDimension().unwrap_or(4096);
    let (w, h) = image.dimensions();
    let factor = (max as f32 / w.max(h) as f32).min(1.0);
    let scaled;
    let source = if factor < 1.0 {
        let (sw, sh) = (((w as f32 * factor) as u32).max(1), ((h as f32 * factor) as u32).max(1));
        scaled = image::imageops::resize(image, sw, sh, image::imageops::FilterType::Triangle);
        &scaled
    } else {
        image
    };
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
    let mut lines = Vec::new();
    for line in result.Lines().ok()? {
        let text = line.Text().map(|t| t.to_string()).unwrap_or_default();
        let mut words = Vec::new();
        for word in line.Words().ok()? {
            if let Ok(r) = word.BoundingRect() {
                let rect = egui::Rect::from_min_size(egui::pos2(r.X / factor, r.Y / factor), egui::vec2(r.Width / factor, r.Height / factor));
                words.push((rect, zeros_in_numbers(&word.Text().map(|t| t.to_string()).unwrap_or_default())));
            }
        }
        let text = text.split(' ').map(zeros_in_numbers).collect::<Vec<_>>().join(" ");
        lines.push((text, words));
    }
    Some(lines)
}

/// The engine reads zeros in numbers as the letter O ("OxOf7a…", "2O26"). In a word that is
/// plainly a number, O means 0: a hex word starting `0x` (hex has no O), or one made only of
/// digits, O and number punctuation with at least one digit. Other words are left alone.
fn zeros_in_numbers(word: &str) -> String {
    let is_o = |c: char| c == 'O' || c == 'o';
    let mut chars = word.chars();
    if let (Some(first), Some('x' | 'X')) = (chars.next(), chars.next())
        && (first == '0' || is_o(first))
    {
        let rest = chars.as_str();
        if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_hexdigit() || is_o(c) || c == '.' || c == '…') && rest.chars().any(|c| c.is_ascii_hexdigit()) {
            return format!("0{}{}", &word[first.len_utf8()..first.len_utf8() + 1], rest.replace(['O', 'o'], "0"));
        }
        return word.to_string();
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
        assert_eq!(zeros_in_numbers(&hash.replace('0', "O")), hash);
        assert_eq!(zeros_in_numbers("OxOf7a27...2e34fd"), "0x0f7a27...2e34fd");
        assert_eq!(zeros_in_numbers("oXo1"), "0X01");
        assert_eq!(zeros_in_numbers("2O26/12/15"), "2026/12/15");
        assert_eq!(zeros_in_numbers("1O42"), "1042");
        assert_eq!(zeros_in_numbers("47,74O.5O"), "47,740.50");
        // Words, and things that only look a little like numbers, stay as read.
        for word in ["OK", "Order", "O", "Ox", "Oxford", "0xZZ", "A12-O53", "To", "From", "Finalized", "", "·"] {
            assert_eq!(zeros_in_numbers(word), word);
        }
    }

    #[test]
    fn blank_image_has_no_text() {
        let r = recognize(&white(400, 200));
        assert!(r.text.trim().is_empty() && r.codes.is_empty(), "{r:?}");
    }
}
