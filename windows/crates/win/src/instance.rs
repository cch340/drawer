//! One copy of a tool at a time. A second launch (for example, Windows opening one of the
//! tool's links) hands its link to the running instance and exits.
//!
//! The running instance owns a hidden top-level window of a class the tool names. It receives
//! global shortcut presses (`WM_HOTKEY`), links from second launches (`WM_COPYDATA`), theme
//! changes (`WM_SETTINGCHANGE`) and, if asked, clipboard changes (`WM_CLIPBOARDUPDATE`), and
//! passes them on as [`ShellMessage`]s.

use std::collections::HashSet;
use std::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

const COPY_LINK: usize = 1;
const COPY_ALREADY_RUNNING: usize = 2;
const COPY_QUIT: usize = 3;

/// What the message window passes on.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ShellMessage {
    /// A global shortcut was pressed (its registration id, see [`crate::hotkeys`]).
    HotKey(i32),
    /// A second launch handed over a link.
    Link(String),
    /// The tool was opened again, with no link.
    AlreadyRunning,
    /// An installer or uninstaller asks the tool to quit.
    Quit,
    /// Windows switched between light and dark.
    ThemeChanged,
    /// The clipboard changed (only after `crate::clipboard::add_listener` for this window).
    ClipboardChanged,
}

pub struct OwnedMutex(HANDLE);

impl Drop for OwnedMutex {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub enum Instance {
    /// This is the first copy; it stays first while the mutex is held.
    Primary(OwnedMutex),
    Secondary,
}

/// Takes the named mutex (for example `Local\Cropmark.SingleInstance`), or finds it taken.
pub fn acquire(mutex_name: &str) -> Instance {
    unsafe {
        match CreateMutexW(None, false, &HSTRING::from(mutex_name)) {
            Ok(handle) if GetLastError() != ERROR_ALREADY_EXISTS => Instance::Primary(OwnedMutex(handle)),
            Ok(handle) => {
                let _ = CloseHandle(handle);
                Instance::Secondary
            }
            Err(_) => Instance::Secondary,
        }
    }
}

/// Hands `link` (or "I was opened again") to the running instance's message window. Lets it
/// take the foreground, so something started by a link can focus its window.
pub fn forward_to_primary(window_class: &str, link: Option<&str>) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    unsafe {
        let Ok(hwnd) = FindWindowW(&HSTRING::from(window_class), None) else { return false };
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

/// Asks the running instance to quit, as from its menu, and waits up to `ms` milliseconds for it.
/// True once none is running (or none was). A version from before this message only opens its
/// Settings, so it stays.
pub fn quit_primary(window_class: &str, mutex_name: &str, ms: u32) -> bool {
    let mut pid = 0u32;
    unsafe {
        if let Ok(hwnd) = FindWindowW(&HSTRING::from(window_class), None) {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let data = COPYDATASTRUCT { dwData: COPY_QUIT, cbData: 0, lpData: std::ptr::null_mut() };
            // One that has stopped answering mustn't keep Setup waiting for good.
            SendMessageTimeoutW(hwnd, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, ms.min(5000), None);
        }
    }
    let until = std::time::Instant::now() + std::time::Duration::from_millis(ms.into());
    while matches!(acquire(mutex_name), Instance::Secondary) {
        if std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    // Its name is free a moment before its exe is.
    pid == 0 || crate::access::wait_for_exit(pid, 5000)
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

type Handler = Box<dyn Fn(ShellMessage)>;

/// Makes the hidden message window, of class `window_class` (what [`forward_to_primary`] looks
/// for). `on_message` runs on this thread, from inside the window's message handling.
pub fn create_message_window(window_class: &str, title: &str, on_message: impl Fn(ShellMessage) + 'static) -> MessageWindow {
    static REGISTERED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let instance = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let class = HSTRING::from(window_class);
    {
        let mut registered = REGISTERED.lock().expect("class list lock");
        if registered.get_or_insert_with(HashSet::new).insert(window_class.to_string()) {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: windows::core::PCWSTR(class.as_ptr()),
                ..Default::default()
            };
            unsafe { RegisterClassExW(&wc) };
        }
    }
    let handler: *mut Handler = Box::into_raw(Box::new(Box::new(on_message)));
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            &class,
            &HSTRING::from(title),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            Some(handler as *const _),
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
        let handler = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Handler;
        if handler.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(handler));
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let handler = &*handler;
        match msg {
            WM_HOTKEY => {
                handler(ShellMessage::HotKey(wparam.0 as i32));
                LRESULT(0)
            }
            WM_COPYDATA => {
                let data = &*(lparam.0 as *const COPYDATASTRUCT);
                let message = match data.dwData {
                    COPY_LINK => {
                        let units = std::slice::from_raw_parts(data.lpData as *const u16, data.cbData as usize / 2);
                        ShellMessage::Link(String::from_utf16_lossy(units))
                    }
                    COPY_QUIT => ShellMessage::Quit,
                    _ => ShellMessage::AlreadyRunning,
                };
                handler(message);
                LRESULT(1)
            }
            WM_CLIPBOARDUPDATE => {
                handler(ShellMessage::ClipboardChanged);
                LRESULT(0)
            }
            WM_SETTINGCHANGE => {
                let area = lparam.0 as *const u16;
                if !area.is_null() {
                    let len = (0..).take_while(|&i| *area.add(i) != 0).count();
                    if String::from_utf16_lossy(std::slice::from_raw_parts(area, len)) == "ImmersiveColorSet" {
                        handler(ShellMessage::ThemeChanged);
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn a_second_acquire_is_secondary() {
        let name = format!(r"Local\DrawerWinTest.{}", std::process::id());
        let first = acquire(&name);
        assert!(matches!(first, Instance::Primary(_)));
        assert!(matches!(acquire(&name), Instance::Secondary));
        drop(first);
        assert!(matches!(acquire(&name), Instance::Primary(_)), "free again once the first is gone");
    }

    #[test]
    fn quitting_waits_for_the_running_copy() {
        let id = std::process::id();
        let (class, name) = (format!("DrawerWinTestQuit{id}"), format!(r"Local\DrawerWinTestQuit.{id}"));
        assert!(quit_primary(&class, &name, 0), "none is running");
        let held = acquire(&name);
        assert!(!quit_primary(&class, &name, 150), "one that doesn't listen stays");
        drop(held);
        assert!(quit_primary(&class, &name, 0));
    }

    #[test]
    fn links_reach_the_message_window() {
        let class = format!("DrawerWinTestWindow{}", std::process::id());
        let got = Rc::new(RefCell::new(Vec::new()));
        let sink = got.clone();
        let window = create_message_window(&class, "test", move |m| sink.borrow_mut().push(m));
        // SendMessage to a window on this thread runs its handler directly.
        assert!(forward_to_primary(&class, Some("tool://area")));
        assert!(forward_to_primary(&class, None));
        assert_eq!(*got.borrow(), [ShellMessage::Link("tool://area".into()), ShellMessage::AlreadyRunning]);
        drop(window);
        assert!(!forward_to_primary(&class, None), "no window once it's destroyed");
    }
}
