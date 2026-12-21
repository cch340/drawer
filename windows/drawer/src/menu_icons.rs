//! Icons for the tray menu: Segoe Fluent Icons glyphs (the ones Settings' sidebar uses), drawn
//! with GDI at the size Windows gives small icons at the screen's scale, in the menu's text
//! color, and set straight on the menu's items. muda's own menu icons are always 16 × 16 pixels,
//! which blurs at 150% and 200%.

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FW_NORMAL, GdiFlush, GetSysColor, GetTextFaceW, HBITMAP,
    HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, SYS_COLOR_INDEX, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{HMENU, MENUITEMINFOW, MIIM_BITMAP, SM_CXSMICON, SetMenuItemInfoW};
use windows::core::PCWSTR;

/// `COLOR_MENUTEXT`: the text color of menus (dark in Windows' light menus, and the right
/// color in a high contrast theme).
const COLOR_MENUTEXT: SYS_COLOR_INDEX = SYS_COLOR_INDEX(7);

/// Bitmaps set on menu items. A menu shows its bitmaps without copying them, so they're kept
/// until the menu they're on has been replaced.
#[derive(Default)]
pub struct MenuIcons(Vec<HBITMAP>);

impl MenuIcons {
    /// Puts `glyph` on item `position` of the popup menu `hmenu` (from
    /// `ContextMenu::hpopupmenu`). Does nothing if the glyph can't be drawn.
    pub fn set(&mut self, hmenu: isize, position: u32, glyph: char) {
        let Some(bitmap) = glyph_bitmap(glyph, icon_size(), menu_text_color()) else { return };
        let info = MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_BITMAP, hbmpItem: bitmap, ..Default::default() };
        if unsafe { SetMenuItemInfoW(HMENU(hmenu as *mut _), position, true, &info) }.is_ok() {
            self.0.push(bitmap);
        } else {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
            }
        }
    }
}

impl Drop for MenuIcons {
    fn drop(&mut self) {
        for bitmap in self.0.drain(..) {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
            }
        }
    }
}

/// The side of a small icon at the screen's scale: 16 pixels at 100%, 24 at 150%, 32 at 200%.
fn icon_size() -> i32 {
    unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) }.max(16)
}

fn menu_text_color() -> [u8; 3] {
    let c = unsafe { GetSysColor(COLOR_MENUTEXT) };
    [(c & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, ((c >> 16) & 0xFF) as u8]
}

/// `glyph`, `size` × `size` pixels, in `color` ([r, g, b]) on a clear background: a 32-bit
/// bitmap with premultiplied alpha, as menus take it.
fn glyph_bitmap(glyph: char, size: i32, color: [u8; 3]) -> Option<HBITMAP> {
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let bitmap = draw(dc, glyph, size, color);
        let _ = DeleteDC(dc);
        bitmap
    }
}

unsafe fn draw(dc: HDC, glyph: char, size: i32, [r, g, b]: [u8; 3]) -> Option<HBITMAP> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bitmap = unsafe { CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    if bits.is_null() {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        }
        return None;
    }
    let font = icon_font(dc, size);
    unsafe {
        let old_bitmap = SelectObject(dc, HGDIOBJ(bitmap.0));
        let old_font = SelectObject(dc, HGDIOBJ(font.0));
        // White on black: the red channel is then how much of each pixel the glyph covers.
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        SetBkMode(dc, TRANSPARENT);
        let mut text: Vec<u16> = glyph.encode_utf16(&mut [0; 2]).to_vec();
        let mut rect = RECT { left: 0, top: 0, right: size, bottom: size };
        DrawTextW(dc, &mut text, &mut rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        let _ = GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u8, (size * size * 4) as usize);
        for px in pixels.as_chunks_mut::<4>().0 {
            let a = px[0].max(px[1]).max(px[2]) as u32;
            // BGRA, premultiplied.
            px[0] = (b as u32 * a / 255) as u8;
            px[1] = (g as u32 * a / 255) as u8;
            px[2] = (r as u32 * a / 255) as u8;
            px[3] = a as u8;
        }
        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(HGDIOBJ(font.0));
    }
    Some(bitmap)
}

/// Segoe Fluent Icons (Windows 11), or Segoe MDL2 Assets (Windows 10), which has the same
/// glyphs, `size` pixels high, with grayscale smoothing.
fn icon_font(dc: HDC, size: i32) -> HFONT {
    let make = |face: &str| {
        let face: Vec<u16> = face.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            CreateFontW(-size, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, PCWSTR(face.as_ptr()))
        }
    };
    let font = make("Segoe Fluent Icons");
    let mut face = [0u16; 64];
    let len = unsafe {
        let old = SelectObject(dc, HGDIOBJ(font.0));
        let len = GetTextFaceW(dc, Some(&mut face));
        SelectObject(dc, old);
        len
    };
    if String::from_utf16_lossy(&face[..len.max(1) as usize - 1]) == "Segoe Fluent Icons" {
        return font;
    }
    unsafe {
        let _ = DeleteObject(HGDIOBJ(font.0));
    }
    make("Segoe MDL2 Assets")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glyph_is_drawn_in_the_color_with_clear_corners() {
        let size = 32;
        let bitmap = glyph_bitmap('\u{E713}', size, [0x20, 0x40, 0x60]).expect("drawn");
        // Read the pixels back through a DIB copy.
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (size * size * 4) as usize];
        unsafe {
            let dc = CreateCompatibleDC(None);
            let lines = windows::Win32::Graphics::Gdi::GetDIBits(dc, bitmap, 0, size as u32, Some(pixels.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            assert_eq!(lines, size);
        }
        assert_eq!(&pixels[..4], &[0, 0, 0, 0], "the corner is clear");
        let solid: Vec<&[u8; 4]> = pixels.as_chunks::<4>().0.iter().filter(|p| p[3] == 255).collect();
        assert!(solid.len() > 20, "the gear has solid pixels: {}", solid.len());
        assert!(solid.iter().all(|p| p[..3] == [0x60, 0x40, 0x20]), "in the color (BGR)");
        assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]), "premultiplied");
    }
}
