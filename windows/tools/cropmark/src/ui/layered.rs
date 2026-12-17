//! Win32 layered windows drawn in software (tiny-skia) and shown with `UpdateLayeredWindow`,
//! which gives real per-pixel transparency: toasts, pins and the scrolling border.
//! Input arrives as `AppEvent::Layered { id, input }`.

use crate::PixelRect;
use crate::app::events::AppEvent;
use std::sync::Once;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, ScreenToClient, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;
use winit::event_loop::EventLoopProxy;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LayeredInput {
    Down { x: i32, y: i32 },
    DoubleClick { x: i32, y: i32 },
    Move { x: i32, y: i32 },
    Leave,
    Wheel { notches: f32, x: i32, y: i32 },
    RightClick { x: i32, y: i32 },
    Key { vk: u16 },
    Timer,
}

/// What the window procedure needs: who to tell, and as which id.
struct Target {
    id: u32,
    proxy: EventLoopProxy<AppEvent>,
    tracking_leave: bool,
}

pub struct LayeredWindow {
    hwnd: HWND,
}

const CLASS: windows::core::PCWSTR = w!("CropmarkLayered");
const TIMER_ID: usize = 1;
/// Not exported by the `windows` crate's window-message module.
const WM_MOUSELEAVE: u32 = 0x02A3;

impl LayeredWindow {
    /// A hidden layered window at `rect`. Click-through windows never take the mouse or focus.
    pub fn new(id: u32, rect: PixelRect, click_through: bool, proxy: EventLoopProxy<AppEvent>) -> LayeredWindow {
        static REGISTER: Once = Once::new();
        let instance = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        REGISTER.call_once(|| unsafe {
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&class);
        });
        let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        if click_through {
            ex |= WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
        }
        let target = Box::into_raw(Box::new(Target { id, proxy, tracking_leave: false }));
        let hwnd = unsafe {
            CreateWindowExW(
                ex,
                CLASS,
                w!("Cropmark"),
                WS_POPUP,
                rect.x,
                rect.y,
                rect.w.max(1) as i32,
                rect.h.max(1) as i32,
                None,
                None,
                Some(instance.into()),
                Some(target as *const _),
            )
            .expect("CreateWindowExW for a layered window")
        };
        crate::ui::exclude::exclude_from_capture(hwnd);
        LayeredWindow { hwnd }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Shows `pixmap` (premultiplied RGBA) with its top-left at `at`, at `opacity` (0–255).
    pub fn update(&self, pixmap: &tiny_skia::Pixmap, at: (i32, i32), opacity: u8) {
        let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
        unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            if let Ok(bitmap) = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
                for (d, s) in dst.chunks_exact_mut(4).zip(pixmap.data().chunks_exact(4)) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = s[3];
                }
                let old = SelectObject(memory, bitmap.into());
                let position = POINT { x: at.0, y: at.1 };
                let size = SIZE { cx: w, cy: h };
                let source = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: opacity,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    self.hwnd,
                    Some(screen),
                    Some(&position),
                    Some(&size),
                    Some(memory),
                    Some(&source),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                SelectObject(memory, old);
                let _ = DeleteObject(bitmap.into());
            }
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
        }
    }

    pub fn show(&self, activate: bool) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if activate { SW_SHOW } else { SW_SHOWNOACTIVATE });
            if activate {
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// Sends `LayeredInput::Timer` every `ms` milliseconds until `kill_timer`.
    pub fn set_timer(&self, ms: u32) {
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_ID, ms, None);
        }
    }

    pub fn kill_timer(&self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_ID);
        }
    }

    /// Starts moving the window with the mouse, as if its title bar were dragged.
    pub fn begin_move(&self) {
        unsafe {
            let _ = ReleaseCapture();
            SendMessageW(self.hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
        }
    }

    /// The window's current rect on screen.
    pub fn rect(&self) -> PixelRect {
        let mut r = windows::Win32::Foundation::RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
        }
        PixelRect::from_corners((r.left, r.top), (r.right, r.bottom))
    }
}

impl Drop for LayeredWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn loword_signed(l: LPARAM) -> i32 {
    (l.0 & 0xFFFF) as i16 as i32
}

fn hiword_signed(l: LPARAM) -> i32 {
    ((l.0 >> 16) & 0xFFFF) as i16 as i32
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let target = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Target;
        if target.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(target));
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let target = &mut *target;
        let (x, y) = (loword_signed(lparam), hiword_signed(lparam));
        let input = match msg {
            WM_LBUTTONDOWN => Some(LayeredInput::Down { x, y }),
            WM_LBUTTONDBLCLK => Some(LayeredInput::DoubleClick { x, y }),
            WM_MOUSEMOVE => {
                if !target.tracking_leave {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut track);
                    target.tracking_leave = true;
                }
                Some(LayeredInput::Move { x, y })
            }
            WM_MOUSELEAVE => {
                target.tracking_leave = false;
                Some(LayeredInput::Leave)
            }
            WM_MOUSEWHEEL => {
                // Wheel positions are in screen coordinates.
                let mut p = POINT { x, y };
                let _ = ScreenToClient(hwnd, &mut p);
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
                Some(LayeredInput::Wheel { notches: delta / 120.0, x: p.x, y: p.y })
            }
            WM_RBUTTONUP => Some(LayeredInput::RightClick { x, y }),
            WM_KEYDOWN => Some(LayeredInput::Key { vk: wparam.0 as u16 }),
            WM_TIMER if wparam.0 == TIMER_ID => Some(LayeredInput::Timer),
            _ => None,
        };
        match input {
            Some(input) => {
                let _ = target.proxy.send_event(AppEvent::Layered { id: target.id, input });
                if msg == WM_KEYDOWN || msg == WM_TIMER { LRESULT(0) } else { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
            None => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
