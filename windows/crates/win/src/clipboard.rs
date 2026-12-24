//! The clipboard: writing (text, images, file lists) and reading it back, plus the change
//! listener a clipboard history needs.
//!
//! Images go on as PNG (for apps that read it, with full quality) and as `CF_DIBV5` (which
//! Windows also offers as `CF_DIB` to older apps such as Paint). Reading prefers PNG and falls
//! back to the DIB.
//!
//! A history must leave alone what apps mark as private: [`Snapshot::private`] is set when
//! the clipboard carries any of the formats password managers use for that.

use image::RgbaImage;
use std::path::PathBuf;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardOwner, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};

pub const CF_UNICODETEXT: u32 = 13;
pub const CF_HDROP: u32 = 15;
pub const CF_DIB: u32 = 8;
pub const CF_DIBV5: u32 = 17;
/// Formatted text, as browsers and Office put it on (registered format names).
pub const HTML_FORMAT: &str = "HTML Format";
pub const RTF_FORMAT: &str = "Rich Text Format";

/// Formats apps add to say "don't keep this": a history skips content that has any of them
/// (or `CanIncludeInClipboardHistory` set to 0).
pub const PRIVATE_FORMATS: [&str; 2] = ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"];
const HISTORY_OPT_IN: &str = "CanIncludeInClipboardHistory";

/// The id of a registered (named) clipboard format, registering it if needed.
pub fn format_id(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(&windows::core::HSTRING::from(name)) }
}

/// Changes every time the clipboard's content changes.
pub fn sequence_number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// Asks Windows to send `WM_CLIPBOARDUPDATE` to `hwnd` after every clipboard change (see
/// `crate::instance::ShellMessage::ClipboardChanged`).
pub fn add_listener(hwnd: HWND) -> Result<(), String> {
    unsafe { AddClipboardFormatListener(hwnd) }.map_err(|e| format!("couldn't watch the clipboard: {e}"))
}

pub fn remove_listener(hwnd: HWND) {
    unsafe {
        let _ = RemoveClipboardFormatListener(hwnd);
    }
}

// ---------------------------------------------------------------------------------------
// Writing

/// One thing to put on the clipboard. Several go on together, as alternative formats.
pub enum Data<'a> {
    Text(&'a str),
    /// The image and its scale (DPI / 96), as PNG and `CF_DIBV5`.
    Image(&'a RgbaImage, f32),
    /// Files, as Explorer puts them on (`CF_HDROP`).
    Files(&'a [PathBuf]),
    /// An empty value of a named format, for example a marker a tool uses to recognize its
    /// own writes.
    Marker(&'a str),
    /// Bytes of a named format, as they were read (for example [`HTML_FORMAT`]).
    Named(&'a str, &'a [u8]),
}

/// Replaces the clipboard's content with `items`.
pub fn write(items: &[Data]) -> Result<(), String> {
    let mut prepared: Vec<(u32, Vec<u8>)> = Vec::new();
    for item in items {
        match item {
            Data::Text(text) => prepared.push((CF_UNICODETEXT, utf16_z(text))),
            Data::Image(image, scale) => {
                prepared.push((format_id("PNG"), crate::png::encode_png(image, *scale)));
                prepared.push((CF_DIBV5, dib_v5(image, *scale)));
            }
            Data::Files(paths) => prepared.push((CF_HDROP, dropfiles(paths))),
            // SetClipboardData needs some memory; one byte says nothing.
            Data::Marker(name) => prepared.push((format_id(name), vec![0])),
            Data::Named(name, bytes) => prepared.push((format_id(name), bytes.to_vec())),
        }
    }
    with_clipboard(|| prepared.iter().try_for_each(|(format, bytes)| put(*format, bytes)))
}

pub fn copy_image(image: &RgbaImage, scale: f32) -> Result<(), String> {
    write(&[Data::Image(image, scale)])
}

pub fn copy_text(text: &str) -> Result<(), String> {
    write(&[Data::Text(text)])
}

fn utf16_z(text: &str) -> Vec<u8> {
    text.encode_utf16().chain(std::iter::once(0)).flat_map(|u| u.to_le_bytes()).collect()
}

/// Opens the clipboard, retrying briefly while another app holds it.
fn open() -> Result<(), String> {
    for _ in 0..5 {
        if unsafe { OpenClipboard(None) }.is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Err("another app is using the clipboard".into())
}

/// Opens the clipboard, empties it, runs `f`.
fn with_clipboard(f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    open()?;
    let result = unsafe { EmptyClipboard() }.map_err(|e| e.to_string()).and_then(|_| f());
    unsafe {
        let _ = CloseClipboard();
    }
    result
}

/// Puts `bytes` on the (open) clipboard as `format`.
fn put(format: u32, bytes: &[u8]) -> Result<(), String> {
    unsafe {
        let memory: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| e.to_string())?;
        let target = GlobalLock(memory) as *mut u8;
        if target.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err("couldn't lock clipboard memory".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        let _ = GlobalUnlock(memory);
        // On success the clipboard owns the memory.
        SetClipboardData(format, Some(HANDLE(memory.0))).map(|_| ()).map_err(|e| {
            let _ = GlobalFree(Some(memory));
            e.to_string()
        })
    }
}

/// A `DROPFILES` header and the paths as a double-null-terminated UTF-16 list.
fn dropfiles(paths: &[PathBuf]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&20u32.to_le_bytes()); // pFiles: the list starts after this header
    out.extend_from_slice(&[0; 8]); // pt
    out.extend_from_slice(&0u32.to_le_bytes()); // fNC
    out.extend_from_slice(&1u32.to_le_bytes()); // fWide
    for path in paths {
        use std::os::windows::ffi::OsStrExt;
        out.extend(path.as_os_str().encode_wide().chain(Some(0)).flat_map(|u| u.to_le_bytes()));
    }
    out.extend_from_slice(&[0, 0]);
    out
}

/// A `BITMAPV5HEADER` plus bottom-up BGRA rows, tagged sRGB.
fn dib_v5(image: &RgbaImage, scale: f32) -> Vec<u8> {
    use windows::Win32::Graphics::Gdi::{BI_BITFIELDS, BITMAPV5HEADER};
    let (w, h) = image.dimensions();
    let per_metre = (96.0 * scale / 0.0254).round() as i32;
    let header = BITMAPV5HEADER {
        bV5Size: std::mem::size_of::<BITMAPV5HEADER>() as u32,
        bV5Width: w as i32,
        bV5Height: h as i32,
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_BITFIELDS,
        bV5SizeImage: w * h * 4,
        bV5XPelsPerMeter: per_metre,
        bV5YPelsPerMeter: per_metre,
        bV5RedMask: 0x00FF_0000,
        bV5GreenMask: 0x0000_FF00,
        bV5BlueMask: 0x0000_00FF,
        bV5AlphaMask: 0xFF00_0000,
        bV5CSType: 0x7352_4742, // 'sRGB'
        bV5Intent: 4,           // LCS_GM_IMAGES
        ..Default::default()
    };
    let header_bytes =
        unsafe { std::slice::from_raw_parts(&header as *const _ as *const u8, std::mem::size_of::<BITMAPV5HEADER>()) };
    let mut out = Vec::with_capacity(header_bytes.len() + (w * h * 4) as usize);
    out.extend_from_slice(header_bytes);
    for y in (0..h).rev() {
        for x in 0..w {
            let [r, g, b, a] = image.get_pixel(x, y).0;
            out.extend_from_slice(&[b, g, r, a]);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------
// Reading

/// What the clipboard held, read in one go.
#[derive(Default, Debug)]
pub struct Snapshot {
    /// Every format on offer, in the order the app put them on.
    pub formats: Vec<u32>,
    /// The app marked the content as not for clipboard histories (see [`PRIVATE_FORMATS`]).
    pub private: bool,
    /// Whether the given marker format (see [`Data::Marker`]) is on.
    pub marked: bool,
    pub text: Option<String>,
    pub files: Vec<PathBuf>,
    /// PNG bytes, as the app offered them.
    pub png: Option<Vec<u8>>,
    /// The `CF_DIBV5` or `CF_DIB` bytes, when there was no PNG.
    pub dib: Option<Vec<u8>>,
    /// The formatted versions of the text, as the app offered them (read only with text).
    pub html: Option<Vec<u8>>,
    pub rtf: Option<Vec<u8>>,
}

impl Snapshot {
    /// The image, from the PNG or the DIB.
    pub fn image(&self) -> Option<RgbaImage> {
        if let Some(png) = &self.png
            && let Ok(img) = image::load_from_memory(png)
        {
            return Some(img.to_rgba8());
        }
        self.dib.as_deref().and_then(dib_to_rgba)
    }
}

/// Reads the clipboard: text, files and an image (images up to `max_image_bytes`), and
/// whether `marker` is on. Private content is reported, not read.
pub fn read(marker: Option<&str>, max_image_bytes: usize) -> Result<Snapshot, String> {
    let opt_in = format_id(HISTORY_OPT_IN);
    let marker_id = marker.map(format_id);
    let png_id = format_id("PNG");
    open()?;
    let mut snap = Snapshot::default();
    unsafe {
        let mut format = 0;
        loop {
            format = EnumClipboardFormats(format);
            if format == 0 {
                break;
            }
            snap.formats.push(format);
        }
    }
    let has = |f: u32| snap.formats.contains(&f);
    snap.marked = marker_id.is_some_and(has);
    snap.private = marked_private(&snap.formats, has(opt_in).then(|| global_bytes(opt_in, 4)).flatten().as_deref());
    if !snap.private {
        if has(CF_UNICODETEXT) {
            snap.text = global_bytes(CF_UNICODETEXT, usize::MAX).map(|b| text_from_utf16(&b));
            for (name, slot) in [(HTML_FORMAT, &mut snap.html), (RTF_FORMAT, &mut snap.rtf)] {
                let id = format_id(name);
                if snap.formats.contains(&id) {
                    *slot = global_bytes(id, max_image_bytes).map(trim_nul);
                }
            }
        }
        if has(CF_HDROP) {
            snap.files = global_bytes(CF_HDROP, usize::MAX).map(|b| files_from_dropfiles(&b)).unwrap_or_default();
        }
        if has(png_id) {
            snap.png = global_bytes(png_id, max_image_bytes);
        } else if has(CF_DIBV5) {
            snap.dib = global_bytes(CF_DIBV5, max_image_bytes);
        } else if has(CF_DIB) {
            snap.dib = global_bytes(CF_DIB, max_image_bytes);
        }
    }
    unsafe {
        let _ = CloseClipboard();
    }
    // Text on offer that couldn't be fetched (the app hasn't rendered it yet, or it's still
    // writing): not "nothing there", so the caller tries again.
    if !snap.private && has(CF_UNICODETEXT) && snap.text.is_none() {
        return Err("the text on the clipboard isn't ready yet".into());
    }
    Ok(snap)
}

/// Whether content with these `formats` is marked as not for clipboard histories: one of
/// [`PRIVATE_FORMATS`] is on, or `CanIncludeInClipboardHistory` is, set to 0 (`history_opt_in`,
/// its bytes).
pub fn marked_private(formats: &[u32], history_opt_in: Option<&[u8]>) -> bool {
    PRIVATE_FORMATS.iter().any(|name| formats.contains(&format_id(name))) || history_opt_in.is_some_and(|b| b.len() >= 4 && b[..4] == [0, 0, 0, 0])
}

/// The bytes of `format` on the (open) clipboard, if it's there and no bigger than `max`.
fn global_bytes(format: u32, max: usize) -> Option<Vec<u8>> {
    unsafe {
        let handle = GetClipboardData(format).ok()?;
        let memory = HGLOBAL(handle.0);
        let size = GlobalSize(memory);
        if size == 0 || size > max {
            return None;
        }
        let source = GlobalLock(memory) as *const u8;
        if source.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(source, size).to_vec();
        let _ = GlobalUnlock(memory);
        Some(bytes)
    }
}

/// UTF-16LE up to the first null.
/// Text formats such as HTML and RTF end at a NUL (and the memory may be longer).
fn trim_nul(mut bytes: Vec<u8>) -> Vec<u8> {
    if let Some(end) = bytes.iter().position(|b| *b == 0) {
        bytes.truncate(end);
    }
    bytes
}

fn text_from_utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|u| *u != 0).collect();
    String::from_utf16_lossy(&units)
}

/// The paths in a `DROPFILES` block (wide or ANSI).
fn files_from_dropfiles(bytes: &[u8]) -> Vec<PathBuf> {
    if bytes.len() < 20 {
        return Vec::new();
    }
    let start = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let wide = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) != 0;
    let Some(list) = bytes.get(start..) else { return Vec::new() };
    let names: Vec<String> = if wide {
        let units: Vec<u16> = list.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        units.split(|u| *u == 0).take_while(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
    } else {
        list.split(|b| *b == 0).take_while(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect()
    };
    names.into_iter().map(PathBuf::from).collect()
}

/// A packed DIB (`BITMAPINFOHEADER` or a later version, then optional masks or a palette,
/// then the rows) as RGBA. Handles 24- and 32-bit rows, bottom-up or top-down, plain or with
/// bit-field masks. A 32-bit image whose alpha is all zero is treated as opaque (many apps
/// leave the alpha byte unused).
pub fn dib_to_rgba(bytes: &[u8]) -> Option<RgbaImage> {
    let u32_at = |i: usize| bytes.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let header_size = u32_at(0)? as usize;
    let width = u32_at(4)? as i32;
    let height = u32_at(8)? as i32;
    let bit_count = u16::from_le_bytes([*bytes.get(14)?, *bytes.get(15)?]);
    let compression = u32_at(16)?;
    let colors_used = u32_at(32).unwrap_or(0) as usize;
    if width <= 0 || height == 0 || !(bit_count == 24 || bit_count == 32) || header_size < 40 {
        return None;
    }
    const BI_RGB: u32 = 0;
    const BI_BITFIELDS: u32 = 3;
    // Masks: inside a V4/V5 header, or as three DWORDs after a plain 40-byte header.
    let (masks, masks_after_header) = match compression {
        BI_RGB => (None, 0),
        BI_BITFIELDS if header_size >= 52 => (Some((u32_at(40)?, u32_at(44)?, u32_at(48)?, if header_size >= 56 { u32_at(52)? } else { 0 })), 0),
        BI_BITFIELDS => (Some((u32_at(40)?, u32_at(44)?, u32_at(48)?, 0)), 12),
        _ => return None,
    };
    let (w, h) = (width as u32, height.unsigned_abs());
    let bottom_up = height > 0;
    let pixels_at = header_size + masks_after_header + colors_used * 4;
    let stride = (w as usize * bit_count as usize).div_ceil(32) * 4;
    let data = bytes.get(pixels_at..pixels_at + stride * h as usize)?;
    let channel = |px: u32, mask: u32| -> u8 {
        if mask == 0 {
            return 0;
        }
        let shift = mask.trailing_zeros();
        let max = mask >> shift;
        (((px & mask) >> shift) * 255 / max.max(1)) as u8
    };
    let mut image = RgbaImage::new(w, h);
    let mut any_alpha = false;
    for row in 0..h {
        let src = &data[row as usize * stride..];
        let y = if bottom_up { h - 1 - row } else { row };
        for x in 0..w {
            let rgba = if bit_count == 24 {
                let p = &src[x as usize * 3..];
                [p[2], p[1], p[0], 255]
            } else {
                let p = &src[x as usize * 4..];
                let px = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                match masks {
                    Some((r, g, b, a)) => [channel(px, r), channel(px, g), channel(px, b), if a == 0 { 255 } else { channel(px, a) }],
                    None => [p[2], p[1], p[0], p[3]],
                }
            };
            any_alpha |= rgba[3] != 0;
            image.put_pixel(x, y, image::Rgba(rgba));
        }
    }
    if bit_count == 32 && !any_alpha {
        for p in image.pixels_mut() {
            p.0[3] = 255;
        }
    }
    Some(image)
}

/// What to put back on the clipboard after using it for something else: what `saved` held (`image` is its picture).
/// Nothing when an app marked it private: a password manager clears what it copied after a
/// while, but only if the clipboard hasn't changed since, so a password put back would stay,
/// and without its mark other clipboard histories would keep it.
pub fn to_put_back<'a>(saved: &'a Snapshot, image: Option<&'a image::RgbaImage>) -> Vec<Data<'a>> {
    let mut items = Vec::new();
    if saved.private {
        return items;
    }
    if let Some(text) = &saved.text {
        items.push(Data::Text(text));
    }
    if let Some(html) = &saved.html {
        items.push(Data::Named(HTML_FORMAT, html));
    }
    if let Some(rtf) = &saved.rtf {
        items.push(Data::Named(RTF_FORMAT, rtf));
    }
    if !saved.files.is_empty() {
        items.push(Data::Files(&saved.files));
    }
    if let Some(image) = image {
        items.push(Data::Image(image, 1.0));
    }
    items
}

/// The file name of the app that last put something on the clipboard (for example
/// `chrome.exe`), when Windows can say.
pub fn owner_app() -> Option<String> {
    let owner = unsafe { GetClipboardOwner() }.ok()?;
    crate::input::process_name(owner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_copy_is_not_put_back() {
        let ordinary = Snapshot { text: Some("hello".into()), ..Default::default() };
        assert!(matches!(to_put_back(&ordinary, None).as_slice(), [Data::Text("hello")]), "an ordinary copy is put back");
        // `read` sets `private` for each mark (tested there) and reads nothing then;
        // even with text, a private copy gives nothing to put back.
        let private = Snapshot { private: true, text: Some("hunter2".into()), ..Default::default() };
        assert!(to_put_back(&private, None).is_empty());
    }

    fn sample() -> RgbaImage {
        RgbaImage::from_fn(5, 3, |x, y| image::Rgba([(x * 50) as u8, (y * 100) as u8, 7, if x == 0 { 128 } else { 255 }]))
    }

    #[test]
    fn each_private_mark_is_recognized() {
        let text = vec![CF_UNICODETEXT];
        assert!(!marked_private(&text, None), "an ordinary copy");
        for name in PRIVATE_FORMATS {
            assert!(marked_private(&[CF_UNICODETEXT, format_id(name)], None), "{name}");
        }
        assert!(marked_private(&text, Some(&[0, 0, 0, 0])), "CanIncludeInClipboardHistory = 0");
        assert!(!marked_private(&text, Some(&[1, 0, 0, 0])), "CanIncludeInClipboardHistory = 1");
    }

    #[test]
    fn dib_v5_reads_back() {
        let img = sample();
        assert_eq!(dib_to_rgba(&dib_v5(&img, 1.0)), Some(img));
    }

    #[test]
    fn a_24_bit_top_down_dib_reads() {
        // BITMAPINFOHEADER, 2 × 2, top-down (negative height), 24-bit: rows padded to 8 bytes.
        let mut b = Vec::new();
        for v in [40u32, 2, (-2i32) as u32] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&24u16.to_le_bytes());
        b.extend_from_slice(&[0; 24]); // compression .. colors important
        b.extend_from_slice(&[0, 0, 255, 0, 255, 0, 0, 0]); // red, green (BGR), padding
        b.extend_from_slice(&[255, 0, 0, 255, 255, 255, 0, 0]); // blue, white
        let img = dib_to_rgba(&b).unwrap();
        assert_eq!(img.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(1, 0).0, [0, 255, 0, 255]);
        assert_eq!(img.get_pixel(0, 1).0, [0, 0, 255, 255]);
        assert_eq!(img.get_pixel(1, 1).0, [255, 255, 255, 255]);
    }

    #[test]
    fn zero_alpha_32_bit_dibs_are_opaque() {
        let mut b = Vec::new();
        for v in [40u32, 1, 1] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&32u16.to_le_bytes());
        b.extend_from_slice(&[0; 24]);
        b.extend_from_slice(&[10, 20, 30, 0]);
        assert_eq!(dib_to_rgba(&b).unwrap().get_pixel(0, 0).0, [30, 20, 10, 255]);
    }

    #[test]
    fn broken_dibs_are_refused() {
        assert_eq!(dib_to_rgba(&[]), None);
        assert_eq!(dib_to_rgba(&dib_v5(&sample(), 1.0)[..100]), None, "rows cut short");
    }

    #[test]
    fn dropfiles_round_trip() {
        let paths = vec![PathBuf::from(r"C:\a b\one.txt"), PathBuf::from(r"D:\文件.png")];
        assert_eq!(files_from_dropfiles(&dropfiles(&paths)), paths);
        assert!(files_from_dropfiles(&[1, 2]).is_empty());
    }

    #[test]
    fn utf16_stops_at_the_null() {
        assert_eq!(text_from_utf16(&utf16_z("héllo 你好")), "héllo 你好");
    }

    #[test]
    fn formatted_text_ends_at_its_nul() {
        assert_eq!(trim_nul(b"{\\rtf1 x}\0\0\0".to_vec()), b"{\\rtf1 x}");
        assert_eq!(trim_nul(b"no nul".to_vec()), b"no nul");
    }

    #[test]
    #[ignore = "uses the real clipboard"]
    fn clipboard_round_trip() {
        let img = RgbaImage::from_fn(20, 10, |x, y| image::Rgba([(x * 10) as u8, (y * 20) as u8, 50, 255]));
        copy_image(&img, 1.0).unwrap();
        let snap = read(None, usize::MAX).unwrap();
        assert_eq!(snap.image(), Some(img));
        write(&[Data::Text("Drawer 你好"), Data::Marker("DrawerTest.Marker")]).unwrap();
        let snap = read(Some("DrawerTest.Marker"), usize::MAX).unwrap();
        assert_eq!(snap.text.as_deref(), Some("Drawer 你好"));
        assert!(snap.marked && !snap.private);
        let files = vec![std::env::temp_dir()];
        write(&[Data::Files(&files)]).unwrap();
        assert_eq!(read(None, 0).unwrap().files, files);
    }
}
