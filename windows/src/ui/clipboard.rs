//! Clipboard output. Images go on as PNG (for apps that read it, with full quality) and as
//! `CF_DIBV5` (which Windows also offers as `CF_DIB` to older apps such as Paint).

use image::RgbaImage;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

const CF_UNICODETEXT: u32 = 13;
const CF_DIBV5: u32 = 17;

pub fn copy_image(image: &RgbaImage, scale: f32) -> Result<(), String> {
    let png = crate::ui::png::encode_png(image, scale);
    let dib = dib_v5(image, scale);
    let png_format = unsafe { RegisterClipboardFormatW(windows::core::w!("PNG")) };
    with_clipboard(|| {
        put(png_format, &png)?;
        put(CF_DIBV5, &dib)
    })
}

pub fn copy_text(text: &str) -> Result<(), String> {
    let utf16: Vec<u8> = text.encode_utf16().chain(std::iter::once(0)).flat_map(|u| u.to_le_bytes()).collect();
    with_clipboard(|| put(CF_UNICODETEXT, &utf16))
}

/// Opens the clipboard (retrying briefly while another app holds it), empties it, runs `f`.
fn with_clipboard(f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let mut opened = false;
    for _ in 0..5 {
        if unsafe { OpenClipboard(None) }.is_ok() {
            opened = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if !opened {
        return Err("another app is using the clipboard".into());
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "uses the real clipboard"]
    fn clipboard_round_trip() {
        let img = RgbaImage::from_fn(20, 10, |x, y| image::Rgba([(x * 10) as u8, (y * 20) as u8, 50, 255]));
        copy_image(&img, 1.0).unwrap();
        assert!(has_format("PNG"));
        assert!(has_format_id(17)); // CF_DIBV5
        copy_text("Cropmark 你好").unwrap();
        assert!(has_format_id(13)); // CF_UNICODETEXT
    }

    fn has_format(name: &str) -> bool {
        use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
        let id = unsafe { RegisterClipboardFormatW(&windows::core::HSTRING::from(name)) };
        has_format_id(id)
    }

    fn has_format_id(id: u32) -> bool {
        unsafe { windows::Win32::System::DataExchange::IsClipboardFormatAvailable(id).is_ok() }
    }
}
