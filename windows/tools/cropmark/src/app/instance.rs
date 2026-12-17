//! One Cropmark at a time. A second launch (for example, Windows opening a `cropmark://`
//! link) hands its link to the running instance and exits.
//!
//! The running instance owns a hidden top-level window of class `CropmarkMessageWindow`. It
//! receives global shortcut presses (`WM_HOTKEY`), links from second launches
//! (`WM_COPYDATA`) and theme changes (`WM_SETTINGCHANGE`), and posts them as `AppEvent`s.

use super::events::AppEvent;
use std::sync::Once;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;
use winit::event_loop::EventLoopProxy;

const CLASS: windows::core::PCWSTR = w!("CropmarkMessageWindow");
const COPY_LINK: usize = 1;
const COPY_ALREADY_RUNNING: usize = 2;

pub struct OwnedMutex(HANDLE);

impl Drop for OwnedMutex {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub enum Instance {
    Primary(OwnedMutex),
    Secondary,
}

pub fn acquire() -> Instance {
    unsafe {
        match CreateMutexW(None, false, w!("Local\\Cropmark.SingleInstance")) {
            Ok(handle) if GetLastError() != ERROR_ALREADY_EXISTS => Instance::Primary(OwnedMutex(handle)),
            Ok(handle) => {
                let _ = CloseHandle(handle);
                Instance::Secondary
            }
            Err(_) => Instance::Secondary,
        }
    }
}

/// Hands `link` (or "I was opened again") to the running instance. Lets it take the
/// foreground, so a capture started by a link can focus its overlay.
pub fn forward_to_primary(link: Option<&str>) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    unsafe {
        let Ok(hwnd) = FindWindowW(CLASS, None) else { return false };
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let payload: Vec<u16> = link.unwrap_or("").encode_utf16().collect();
        let data = COPYDATASTRUCT {
            dwData: if link.is_some() { COPY_LINK } else { COPY_ALREADY_RUNNING },
            cbData: (payload.len() * 2) as u32,
            lpData: payload.as_ptr() as *mut _,
        };
        SendMessageW(hwnd, WM_COPYDATA, None, Some(LPARAM(&data as *const _ as isize)));
        true
    }
}

pub struct MessageWindow {
    hwnd: HWND,
}

impl MessageWindow {
    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }
}

impl Drop for MessageWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

pub fn create_message_window(proxy: EventLoopProxy<AppEvent>) -> MessageWindow {
    static REGISTER: Once = Once::new();
    let instance = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    REGISTER.call_once(|| unsafe {
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class);
    });
    let proxy = Box::into_raw(Box::new(proxy));
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            w!("Cropmark"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            Some(proxy as *const _),
        )
        .expect("CreateWindowExW for the message window")
    };
    MessageWindow { hwnd }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let proxy = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EventLoopProxy<AppEvent>;
        if proxy.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(proxy));
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let proxy = &*proxy;
        match msg {
            WM_HOTKEY => {
                let _ = proxy.send_event(AppEvent::HotKey(wparam.0 as i32));
                LRESULT(0)
            }
            WM_COPYDATA => {
                let data = &*(lparam.0 as *const COPYDATASTRUCT);
                let event = match data.dwData {
                    COPY_LINK => {
                        let units = std::slice::from_raw_parts(data.lpData as *const u16, data.cbData as usize / 2);
                        AppEvent::Link(String::from_utf16_lossy(units))
                    }
                    _ => AppEvent::AlreadyRunning,
                };
                let _ = proxy.send_event(event);
                LRESULT(1)
            }
            WM_SETTINGCHANGE => {
                let area = lparam.0 as *const u16;
                if !area.is_null() {
                    let len = (0..).take_while(|&i| *area.add(i) != 0).count();
                    if String::from_utf16_lossy(std::slice::from_raw_parts(area, len)) == "ImmersiveColorSet" {
                        let _ = proxy.send_event(AppEvent::ThemeChanged);
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
