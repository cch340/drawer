//! What Drawer's panel shows of a file beside the list: its picture, as File Explorer has it, the
//! start of a text, or what's in a folder. Read in the background, one at a time.

use crate::events::ShellEvent;
use drawer_shell::Proxy;
use drawer_win::search;
use egui::ColorImage;
use image::RgbaImage;
use std::io::Read;
use std::path::Path;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

/// How much of a text is read, in bytes, and how many lines of it are shown.
const MOST: u64 = 64 * 1024;
const LINES: usize = 300;
/// The longest line, in characters.
const WIDEST: usize = 500;

#[derive(Default)]
pub struct Preview {
    pub picture: Option<Arc<ColorImage>>,
    /// `picture` is only its icon.
    pub is_icon: bool,
    /// The start of a text, or the names in a folder.
    pub text: Option<String>,
    /// Its size and date.
    pub about: String,
}

type Ready = Arc<Mutex<Option<(String, Arc<Preview>)>>>;

/// By default it previews nothing (tests).
#[derive(Default)]
pub struct Previews {
    ready: Ready,
    pub proxy: Option<Proxy<ShellEvent>>,
    reader: Option<Sender<(String, u32)>>,
    wanted: String,
}

impl Previews {
    pub fn new(proxy: Proxy<ShellEvent>) -> Previews {
        Previews { proxy: Some(proxy), ..Default::default() }
    }

    /// The preview of `path`, its picture at most `size` pixels wide, once it has been read.
    pub fn of(&mut self, path: &str, size: u32) -> Option<Arc<Preview>> {
        if let Some((of, preview)) = &*self.ready.lock().unwrap_or_else(|e| e.into_inner())
            && of == path
        {
            return Some(preview.clone());
        }
        if self.wanted != path {
            let proxy = self.proxy.clone()?;
            self.wanted = path.into();
            let reader = self.reader.get_or_insert_with(|| {
                let (sender, wanted) = channel::<(String, u32)>();
                let ready = self.ready.clone();
                std::thread::spawn(move || {
                    while let Ok(mut next) = wanted.recv() {
                        // The arrows went on meanwhile.
                        while let Ok(newer) = wanted.try_recv() {
                            next = newer;
                        }
                        let preview = Arc::new(read(Path::new(&next.0), next.1));
                        *ready.lock().unwrap_or_else(|e| e.into_inner()) = Some((next.0, preview));
                        let _ = proxy.send_event(ShellEvent::PanelChanged);
                    }
                });
                sender
            });
            let _ = reader.send((path.into(), size));
        }
        None
    }

    /// The panel closed: a file may be another one by the next time.
    pub fn clear(&mut self) {
        self.wanted.clear();
        *self.ready.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn read(path: &Path, size: u32) -> Preview {
    let Ok(about) = std::fs::metadata(path) else { return Preview { about: "It isn't there any more".into(), ..Default::default() } };
    let mut preview = Preview { about: search::size_and_date(&about), ..Default::default() };
    if about.is_dir() {
        preview.text = Some(names_in(path));
        return preview;
    }
    let color = |image: RgbaImage| Arc::new(ColorImage::from_rgba_premultiplied([image.width() as usize, image.height() as usize], image.as_raw()));
    // Looking into one that's only online would download it.
    if !search::is_online_only(&about) {
        preview.text = start_of(path);
        if preview.text.is_none() {
            preview.picture = search::picture(path, size.min(1024)).map(color);
        }
    }
    if preview.text.is_none() && preview.picture.is_none() {
        (preview.picture, preview.is_icon) = (search::icon(path, 128).map(color), true);
    }
    preview
}

/// Folders first, as File Explorer lists them.
fn names_in(folder: &Path) -> String {
    let Ok(entries) = std::fs::read_dir(folder) else { return "This folder can't be opened".into() };
    let mut names: Vec<(bool, String)> = entries.flatten().take(5000).map(|e| (!e.file_type().is_ok_and(|t| t.is_dir()), e.file_name().to_string_lossy().into_owned())).collect();
    names.retain(|(_, name)| !name.eq_ignore_ascii_case("desktop.ini"));
    names.sort_by_cached_key(|(is_file, name)| (*is_file, name.to_lowercase()));
    match names.len() {
        0 => "This folder is empty".into(),
        n => {
            let mut lines: Vec<String> = names.into_iter().take(LINES).map(|(is_file, name)| if is_file { name } else { format!("{name}\\") }).collect();
            if n > LINES {
                lines.push("…".into());
            }
            lines.join("\n")
        }
    }
}

/// The start of a file that's text, whatever its name says.
fn start_of(path: &Path) -> Option<String> {
    let mut data = Vec::new();
    std::fs::File::open(path).ok()?.take(MOST).read_to_end(&mut data).ok()?;
    let text = as_text(&data)?;
    let mut lines: Vec<String> = text.lines().take(LINES).map(|l| l.chars().take(WIDEST).collect()).collect();
    if lines.len() == LINES || data.len() as u64 == MOST {
        lines.push("…".into());
    }
    Some(lines.join("\n"))
}

/// `data`, the start of a file, as text, if that's what it is.
fn as_text(data: &[u8]) -> Option<String> {
    let wide = |of: fn([u8; 2]) -> u16| Some(String::from_utf16_lossy(&data[2..].as_chunks::<2>().0.iter().map(|b| of(*b)).collect::<Vec<_>>()));
    match data {
        [0xFF, 0xFE, ..] => return wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => return wide(u16::from_be_bytes),
        _ => {}
    }
    // Text for programs, which nobody reads as it is.
    if data.is_empty() || [b"%PDF".as_slice(), b"{\\rtf", b"%!PS"].iter().any(|start| data.starts_with(start)) || data.contains(&0) {
        return None;
    }
    let text = match std::str::from_utf8(data) {
        Ok(text) => text,
        // Cut in the middle of a letter.
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&data[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    Some(text.trim_start_matches('\u{FEFF}').replace('\t', "    "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_text() {
        assert_eq!(as_text("Hé\tb".as_bytes()).as_deref(), Some("Hé    b"));
        assert_eq!(as_text(&"é".as_bytes()[..1]).as_deref(), Some(""), "cut in a letter");
        assert_eq!(as_text(&[0xFF, 0xFE, b'a', 0, b'b', 0]).as_deref(), Some("ab"), "as Notepad wrote it once");
        for not in [b"".as_slice(), b"%PDF-1.7", b"{\\rtf1 x}", b"a\0b", b"\x89PNG\r\n", b"\xE9t\xE9 "] {
            assert_eq!(as_text(not), None, "{not:?}");
        }
    }

    #[test]
    fn a_text_a_folder_and_what_is_gone() {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Sub")).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "line\n".repeat(1000)).unwrap();
        let preview = read(&file, 400);
        let text = preview.text.unwrap();
        assert!(text.lines().count() == LINES + 1 && text.ends_with('…') && preview.picture.is_none() && !preview.about.is_empty());
        assert_eq!(read(&dir, 400).text.as_deref(), Some("Sub\\\na.txt"));
        assert_eq!(read(&dir.join("Sub"), 400).text.as_deref(), Some("This folder is empty"));
        assert!(read(&dir.join("gone.txt"), 400).text.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
