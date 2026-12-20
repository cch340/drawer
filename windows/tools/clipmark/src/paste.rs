//! Putting a clip back on the clipboard, tagged with Clipmark's marker so the listener doesn't
//! record it again. The app then gives the focus back and types Ctrl+V (see `app.rs`).

use crate::capture::OWN_MARKER;
use crate::model::{Clip, Kind};
use crate::store::Store;
use crate::settings::RowsAs;
use drawer_win::clipboard::{self, Data, HTML_FORMAT, RTF_FORMAT};

/// Puts `clip` on the clipboard. Text goes on with its formatting (HTML, RTF) when it was
/// copied with some, so Word or an email keeps the bold and the links. `plain` keeps only
/// text: no formatting, files become their paths, and an image can't be pasted as text.
/// A table row (an image with its text) pastes as `rows_as` says; plain, as its text.
pub fn put_on_clipboard(store: &Store, clip: &Clip, plain: bool, rows_as: RowsAs) -> Result<(), String> {
    let has_text = !clip.text.trim().is_empty();
    // A table row from Cropmark: an image with its text, in a collection or the history.
    let is_row = clip.kind == Kind::Image && (has_text || clip.collection.is_some());
    match clip.kind {
        Kind::Image if has_text && (plain || rows_as == RowsAs::Text) => clipboard::write(&[Data::Text(&clip.text), Data::Marker(OWN_MARKER)]),
        Kind::Image if has_text && rows_as == RowsAs::Both => {
            let png = store.image_png(clip.id).ok_or("the image is missing from the history")?;
            let image = image::load_from_memory(&png).map_err(|e| format!("couldn't read the image: {e}"))?.to_rgba8();
            let image = if is_row { photo_shaped(image) } else { image };
            clipboard::write(&[Data::Image(&image, 1.0), Data::Text(&clip.text), Data::Marker(OWN_MARKER)])
        }
        Kind::Text if plain || !clip.formatted => clipboard::write(&[Data::Text(&clip.text), Data::Marker(OWN_MARKER)]),
        Kind::Text => {
            let (html, rtf) = store.formatting(clip.id);
            let mut items = vec![Data::Text(&clip.text)];
            if let Some(html) = &html {
                items.push(Data::Named(HTML_FORMAT, html));
            }
            if let Some(rtf) = &rtf {
                items.push(Data::Named(RTF_FORMAT, rtf));
            }
            items.push(Data::Marker(OWN_MARKER));
            clipboard::write(&items)
        }
        Kind::Files if plain => clipboard::write(&[Data::Text(&clip.text), Data::Marker(OWN_MARKER)]),
        Kind::Files => {
            let files = clip.files();
            clipboard::write(&[Data::Files(&files), Data::Text(&clip.text), Data::Marker(OWN_MARKER)])
        }
        Kind::Image if plain => Err("an image has no plain text".into()),
        Kind::Image => {
            let png = store.image_png(clip.id).ok_or("the image is missing from the history")?;
            let image = image::load_from_memory(&png).map_err(|e| format!("couldn't read the image: {e}"))?.to_rgba8();
            let image = if is_row { photo_shaped(image) } else { image };
            clipboard::write(&[Data::Image(&image, 1.0), Data::Marker(OWN_MARKER)])
        }
    }
}

/// The longest side may be at most this many times the shortest. Chat apps send a very
/// long, thin picture as a file instead of a photo (Telegram does from 20 : 1), and a table
/// row is usually that shape.
const MAX_RATIO: u32 = 19;

/// A table row padded above and below (or at the sides) with its own background color, so
/// it's no thinner than `MAX_RATIO` : 1. Anything already that shape is unchanged.
pub fn photo_shaped(image: image::RgbaImage) -> image::RgbaImage {
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return image;
    }
    let (new_w, new_h) = if w > MAX_RATIO * h {
        (w, w.div_ceil(MAX_RATIO))
    } else if h > MAX_RATIO * w {
        (h.div_ceil(MAX_RATIO), h)
    } else {
        return image;
    };
    let mut out = image::RgbaImage::from_pixel(new_w, new_h, edge_color(&image));
    image::imageops::replace(&mut out, &image, ((new_w - w) / 2) as i64, ((new_h - h) / 2) as i64);
    out
}

/// The most common color around the image's edge: its background, usually.
fn edge_color(image: &image::RgbaImage) -> image::Rgba<u8> {
    let (w, h) = image.dimensions();
    let mut counts: std::collections::HashMap<[u8; 4], u32> = std::collections::HashMap::new();
    let edge = (0..w).flat_map(|x| [(x, 0), (x, h - 1)]).chain((0..h).flat_map(|y| [(0, y), (w - 1, y)]));
    for (x, y) in edge {
        *counts.entry(image.get_pixel(x, y).0).or_default() += 1;
    }
    let best = counts.into_iter().max_by_key(|&(color, n)| (n, color)).map_or([255, 255, 255, 255], |(c, _)| c);
    image::Rgba(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn a_thin_row_is_padded_to_a_photo_shape_with_its_background() {
        // 1140 × 30 (38 : 1): white with a dark word in the middle.
        let mut row = RgbaImage::from_pixel(1140, 30, Rgba([255, 255, 255, 255]));
        for x in 100..200 {
            for y in 10..20 {
                row.put_pixel(x, y, Rgba([20, 20, 20, 255]));
            }
        }
        let out = photo_shaped(row.clone());
        assert_eq!(out.dimensions(), (1140, 60));
        assert!(out.width() < 20 * out.height(), "under Telegram's 20 : 1");
        assert_eq!(out.get_pixel(0, 0), &Rgba([255, 255, 255, 255]), "padding is the background");
        // The row itself, unchanged, in the middle.
        assert_eq!(image::imageops::crop_imm(&out, 0, 15, 1140, 30).to_image(), row);
    }

    #[test]
    fn photo_shaped_pictures_are_left_alone() {
        let img = RgbaImage::from_pixel(800, 600, Rgba([1, 2, 3, 255]));
        assert_eq!(photo_shaped(img.clone()), img);
        let at_limit = RgbaImage::from_pixel(19 * 40, 40, Rgba([1, 2, 3, 255]));
        assert_eq!(photo_shaped(at_limit.clone()).dimensions(), at_limit.dimensions());
    }

    #[test]
    fn a_tall_thin_strip_is_padded_at_the_sides() {
        let out = photo_shaped(RgbaImage::from_pixel(10, 400, Rgba([0, 0, 0, 255])));
        assert_eq!(out.dimensions(), (22, 400));
    }
}
