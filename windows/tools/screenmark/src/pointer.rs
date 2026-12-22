//! Watching the pointer: where it is, its shape, and clicks, 120 times a second, on a thread of
//! its own. It only looks (no hook), so it can't slow the mouse down.

use crate::clock;
use crate::track::{Shape, to_hex};
use image::RgbaImage;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetObjectW, HGDIOBJ,
    SelectObject,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, CopyImage, DI_NORMAL, DestroyCursor, DrawIconEx, GetCursorInfo, GetIconInfo, HCURSOR, ICONINFO, IMAGE_CURSOR, LR_COPYFROMRESOURCE,
};

/// One look at the pointer. Places are virtual-screen pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
    /// `shape`: an index into the shapes sent so far, or `None` while it's hidden.
    At { at: i64, x: i32, y: i32, shape: Option<usize> },
    /// A shape not seen before; it gets the next index.
    Shape(Shape),
    Down { at: i64, x: i32, y: i32 },
    Up { at: i64 },
}

pub struct Watcher {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Watches until the [`Watcher`] is dropped. `shapes`: also what the pointer looks like.
pub fn watch(shapes: bool, mut tell: impl FnMut(Seen) + Send + 'static) -> Watcher {
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let thread = std::thread::Builder::new()
        .name("screenmark pointer".into())
        .spawn(move || {
            let mut known: Vec<isize> = Vec::new();
            let mut was_down = false;
            // Forget clicks from before.
            for button in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON] {
                unsafe { GetAsyncKeyState(button.0 as i32) };
            }
            while !stopping.load(Ordering::Relaxed) {
                let at = clock::now();
                let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
                if unsafe { GetCursorInfo(&mut info) }.is_ok() {
                    let (x, y) = (info.ptScreenPos.x, info.ptScreenPos.y);
                    if shapes {
                        let shown = info.flags.0 & CURSOR_SHOWING.0 != 0 && !info.hCursor.is_invalid();
                        let handle = info.hCursor.0 as isize;
                        let mut shape = known.iter().position(|k| *k == handle).filter(|_| shown);
                        if shown
                            && shape.is_none()
                            && let Some(s) = picture(info.hCursor)
                        {
                            tell(Seen::Shape(s));
                            known.push(handle);
                            shape = Some(known.len() - 1);
                        }
                        tell(Seen::At { at, x, y, shape });
                    }
                    // The low bit: pressed since the last look, even if it's up again.
                    let state = |vk: i32| unsafe { GetAsyncKeyState(vk) } as u16;
                    let buttons = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].map(|b| state(b.0 as i32));
                    let down = buttons.iter().any(|s| s & 0x8000 != 0);
                    let pressed = buttons.iter().any(|s| s & 1 != 0);
                    if !was_down && (down || pressed) {
                        tell(Seen::Down { at, x, y });
                        was_down = true;
                    }
                    if was_down && !down {
                        tell(Seen::Up { at });
                        was_down = false;
                    }
                }
                std::thread::sleep(Duration::from_millis(8));
            }
        })
        .expect("threads can be made");
    Watcher { stop, thread: Some(thread) }
}

/// The pointer's picture, as sharp as Windows has it (its own come in sizes up to 128), so it
/// can be drawn bigger later.
fn picture(cursor: HCURSOR) -> Option<Shape> {
    let on_screen = size(cursor)?;
    unsafe {
        let big = CopyImage(windows::Win32::Foundation::HANDLE(cursor.0), IMAGE_CURSOR, 128, 128, LR_COPYFROMRESOURCE).ok().map(|h| HCURSOR(h.0));
        let from = big.unwrap_or(cursor);
        let drawn = draw(from);
        if let Some(big) = big {
            let _ = DestroyCursor(big);
        }
        let (image, hotspot) = drawn?;
        // Programs' own pointers are often padded: the width is of the whole picture either way.
        Some(Shape { png: to_hex(&drawer_win::png::encode_png(&image, 1.0)), hotspot, width: on_screen.0 as f32 })
    }
}

fn size(cursor: HCURSOR) -> Option<(i32, i32)> {
    let mut info = ICONINFO::default();
    unsafe {
        GetIconInfo(cursor.into(), &mut info).ok()?;
        let (bitmap, halves) = if info.hbmColor.is_invalid() { (info.hbmMask, 2) } else { (info.hbmColor, 1) };
        let mut b = BITMAP::default();
        let read = GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as *mut _));
        let _ = DeleteObject(info.hbmMask.into());
        let _ = DeleteObject(info.hbmColor.into());
        // One without colors has its two masks on top of each other.
        (read != 0 && b.bmWidth > 0).then_some((b.bmWidth, b.bmHeight / halves))
    }
}

/// Draws a pointer over black and over white: how much they differ is how see-through it is.
fn draw(cursor: HCURSOR) -> Option<(RgbaImage, (f32, f32))> {
    let (w, h) = size(cursor)?;
    let mut info = ICONINFO::default();
    let over = |background: u8| unsafe {
        let dc = CreateCompatibleDC(None);
        let header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(dc), &header, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let old = SelectObject(dc, HGDIOBJ(bitmap.0));
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        pixels.fill(background);
        let drawn = DrawIconEx(dc, 0, 0, cursor.into(), w, h, 0, None, DI_NORMAL).is_ok();
        let _ = GdiFlush();
        let copy = pixels.to_vec();
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(dc);
        drawn.then_some(copy)
    };
    let (black, white) = (over(0)?, over(255)?);
    let mut image = RgbaImage::new(w as u32, h as u32);
    for ((pixel, b), w) in image.pixels_mut().zip(black.chunks(4)).zip(white.chunks(4)) {
        *pixel = image::Rgba(from_two([b[2], b[1], b[0]], [w[2], w[1], w[0]]));
    }
    unsafe {
        GetIconInfo(cursor.into(), &mut info).ok()?;
        let _ = DeleteObject(info.hbmMask.into());
        let _ = DeleteObject(info.hbmColor.into());
    }
    Some((image, (info.xHotspot as f32, info.yHotspot as f32)))
}

/// A pixel's color and opacity, from how it looks over black and over white.
fn from_two(black: [u8; 3], white: [u8; 3]) -> [u8; 4] {
    // A text cursor turns what's under it over: white over black, black over white. There's
    // nothing to turn over here, so it's black.
    if (0..3).all(|i| black[i] > white[i].saturating_add(64)) {
        return [0, 0, 0, 255];
    }
    let clear = (0..3).map(|i| white[i].saturating_sub(black[i])).min().unwrap_or(0);
    let alpha = 255 - clear;
    if alpha == 0 {
        return [0; 4];
    }
    let color = black.map(|c| ((c as u32 * 255 + alpha as u32 / 2) / alpha as u32).min(255) as u8);
    [color[0], color[1], color[2], alpha]
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{IDC_ARROW, IDC_IBEAM, LoadCursorW};

    #[test]
    fn colors_come_back_from_two_backgrounds() {
        assert_eq!(from_two([0; 3], [255; 3]), [0, 0, 0, 0], "nothing there");
        assert_eq!(from_two([200, 100, 0], [200, 100, 0]), [200, 100, 0, 255], "solid");
        assert_eq!(from_two([100, 0, 0], [227, 127, 127]), [199, 0, 0, 128], "half there");
        assert_eq!(from_two([255; 3], [0; 3]), [0, 0, 0, 255], "turned over");
    }

    #[test]
    fn windows_own_pointers_are_sharp_and_see_through() {
        for name in [IDC_ARROW, IDC_IBEAM] {
            let shape = picture(unsafe { LoadCursorW(None, name) }.unwrap()).unwrap();
            let png = crate::track::from_hex(&shape.png).unwrap();
            let image = image::load_from_memory(&png).unwrap().to_rgba8();
            assert!(image.width() >= 32 && shape.width >= 16.0, "{}", image.width());
            let solid = image.pixels().filter(|p| p[3] > 200).count();
            let clear = image.pixels().filter(|p| p[3] == 0).count();
            assert!(solid > 20 && clear > image.pixels().len() / 3, "{solid} solid, {clear} clear");
            assert!(shape.hotspot.0 < image.width() as f32 && shape.hotspot.1 < image.height() as f32);
        }
    }
}
