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
    match clip.kind {
        Kind::Image if has_text && (plain || rows_as == RowsAs::Text) => clipboard::write(&[Data::Text(&clip.text), Data::Marker(OWN_MARKER)]),
        Kind::Image if has_text && rows_as == RowsAs::Both => {
            let png = store.image_png(clip.id).ok_or("the image is missing from the history")?;
            let image = image::load_from_memory(&png).map_err(|e| format!("couldn't read the image: {e}"))?.to_rgba8();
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
            clipboard::write(&[Data::Image(&image, 1.0), Data::Marker(OWN_MARKER)])
        }
    }
}
