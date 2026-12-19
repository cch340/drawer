//! Turning a clipboard change into a clip, or into a reason not to keep it.
//!
//! In order: content the app marked private, Clipmark's own pastes, and copies from ignored
//! apps are never kept. Then files win over text (Explorer puts both on), text over images
//! (Office and browsers add a picture of copied text), and an image is kept last.

use crate::model::{Kind, NewClip};
use crate::settings::Settings;
use drawer_win::clipboard::Snapshot;

/// The format Clipmark adds to its own pastes, so it doesn't record them again.
pub const OWN_MARKER: &str = "Clipmark.OwnPaste";

/// Text longer than this (in characters) is cut: a history isn't for whole books.
pub const MAX_TEXT_CHARS: usize = 2_000_000;
/// Thumbnails fit in this box (pixels): enough for the preview, small for the list.
pub const THUMB_W: u32 = 360;
pub const THUMB_H: u32 = 240;

#[derive(Debug, PartialEq)]
pub enum Decision {
    Keep(NewClip),
    Skip(&'static str),
}

pub fn decide(snap: &Snapshot, source: &str, settings: &Settings) -> Decision {
    if snap.private {
        return Decision::Skip("marked private by the app");
    }
    if snap.marked {
        return Decision::Skip("Clipmark's own paste");
    }
    if settings.ignores_app(source) {
        return Decision::Skip("copied from an ignored app");
    }
    if !snap.files.is_empty() {
        return Decision::Keep(NewClip::files(&snap.files, source));
    }
    if let Some(text) = &snap.text
        && !text.trim().is_empty()
    {
        let text = if text.chars().count() > MAX_TEXT_CHARS { text.chars().take(MAX_TEXT_CHARS).collect() } else { text.clone() };
        return Decision::Keep(NewClip::text(text, source).with_formatting(snap.html.clone(), snap.rtf.clone()));
    }
    if let Some(image) = snap.image() {
        return Decision::Keep(image_clip(&image, source));
    }
    if snap.png.is_some() || snap.dib.is_some() {
        return Decision::Skip("an image Clipmark can't read");
    }
    Decision::Skip("nothing Clipmark keeps (text, images or files)")
}

/// An image clip: the PNG, and a thumbnail that fits `THUMB_W` × `THUMB_H`.
pub fn image_clip(image: &image::RgbaImage, source: &str) -> NewClip {
    let (w, h) = image.dimensions();
    let png = drawer_win::png::encode_png(image, 1.0);
    let scale = (THUMB_W as f32 / w as f32).min(THUMB_H as f32 / h as f32).min(1.0);
    let thumb = if scale < 1.0 {
        let (tw, th) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
        drawer_win::png::encode_png(&image::imageops::thumbnail(image, tw, th), 1.0)
    } else {
        png.clone()
    };
    NewClip { kind: Kind::Image, text: String::new(), image_png: Some(png), thumb_png: Some(thumb), width: w, height: h, source: source.into(), html: None, rtf: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn snap() -> Snapshot {
        Snapshot::default()
    }

    #[test]
    fn private_own_and_ignored_copies_are_skipped() {
        let s = Settings::default();
        let text = Snapshot { text: Some("secret".into()), ..snap() };
        assert_eq!(decide(&Snapshot { private: true, ..Snapshot { text: Some("x".into()), ..snap() } }, "", &s), Decision::Skip("marked private by the app"));
        assert_eq!(decide(&Snapshot { marked: true, text: Some("x".into()), ..snap() }, "", &s), Decision::Skip("Clipmark's own paste"));
        assert_eq!(decide(&text, "KeePassXC.exe", &s), Decision::Skip("copied from an ignored app"));
        assert!(matches!(decide(&text, "notepad.exe", &s), Decision::Keep(_)));
    }

    #[test]
    fn files_then_text_then_image() {
        let s = Settings::default();
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255]));
        let png = drawer_win::png::encode_png(&img, 1.0);
        let all = Snapshot { files: vec![PathBuf::from(r"C:\a.txt")], text: Some("C:\\a.txt".into()), png: Some(png.clone()), ..snap() };
        let Decision::Keep(c) = decide(&all, "explorer.exe", &s) else { panic!() };
        assert_eq!(c.kind, Kind::Files);
        let text_and_image = Snapshot { text: Some("cells".into()), png: Some(png.clone()), ..snap() };
        let Decision::Keep(c) = decide(&text_and_image, "EXCEL.EXE", &s) else { panic!() };
        assert_eq!((c.kind, c.text.as_str(), c.source.as_str()), (Kind::Text, "cells", "EXCEL.EXE"));
        let only_image = Snapshot { text: Some("   \n".into()), png: Some(png), ..snap() };
        let Decision::Keep(c) = decide(&only_image, "", &s) else { panic!() };
        assert_eq!((c.kind, c.width, c.height), (Kind::Image, 4, 4));
    }

    #[test]
    fn unreadable_and_empty_content_is_skipped() {
        let s = Settings::default();
        assert_eq!(decide(&Snapshot { png: Some(vec![1, 2, 3]), ..snap() }, "", &s), Decision::Skip("an image Clipmark can't read"));
        assert_eq!(decide(&snap(), "", &s), Decision::Skip("nothing Clipmark keeps (text, images or files)"));
    }

    #[test]
    fn thumbnails_fit_the_box_and_small_images_stay() {
        let big = image::RgbaImage::new(1440, 480);
        let c = image_clip(&big, "");
        let thumb = image::load_from_memory(c.thumb_png.as_ref().unwrap()).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (360, 120));
        let small = image::RgbaImage::new(10, 10);
        let c = image_clip(&small, "");
        assert_eq!(c.thumb_png, c.image_png);
    }
}
