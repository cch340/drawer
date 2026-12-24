//! Working with other apps' windows: which one is in front, giving it the focus back, typing a
//! shortcut into it, and where its text cursor is.

use windows::Win32::Foundation::{CloseHandle, HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL,
    VK_LMENU, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, IsWindow,
    SetForegroundWindow,
};

/// The window in front, if any.
pub fn foreground_window() -> Option<HWND> {
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.is_invalid()).then_some(hwnd)
}

pub fn is_window(hwnd: HWND) -> bool {
    unsafe { IsWindow(Some(hwnd)) }.as_bool()
}

/// Brings `hwnd` to the front with the keyboard focus. Windows only lets the app the user is
/// using do that; a tap of Alt (which opens no menu when released alone) counts as using it.
pub fn bring_to_front(hwnd: HWND) -> bool {
    unsafe {
        if SetForegroundWindow(hwnd).as_bool() {
            return true;
        }
        send_keys(&[(VK_LMENU, true), (VK_LMENU, false)]);
        SetForegroundWindow(hwnd).as_bool()
    }
}

/// Sends `(key, down)` presses to whatever has the focus.
pub fn send_keys(keys: &[(VIRTUAL_KEY, bool)]) -> u32 {
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|&(vk, down)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP }, time: 0, dwExtraInfo: 0 },
            },
        })
        .collect();
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) }
}

/// The presses for Ctrl+`key`, first releasing Shift, Alt and Windows if they're held (from
/// the shortcut that opened a tool, say), so the app sees exactly Ctrl+`key`.
pub fn ctrl_combo(key: VIRTUAL_KEY, held: impl Fn(VIRTUAL_KEY) -> bool) -> Vec<(VIRTUAL_KEY, bool)> {
    let mut keys: Vec<(VIRTUAL_KEY, bool)> =
        [VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].into_iter().filter(|k| held(*k)).map(|k| (k, false)).collect();
    keys.extend([(VK_CONTROL, true), (key, true), (key, false), (VK_CONTROL, false)]);
    keys
}

/// Whether `key` is held down now.
pub fn is_down(key: VIRTUAL_KEY) -> bool {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(key.0 as i32) < 0 }
}

/// Types Ctrl+V into whatever has the focus.
pub fn send_paste() -> bool {
    let keys = ctrl_combo(windows::Win32::UI::Input::KeyboardAndMouse::VK_V, is_down);
    send_keys(&keys) as usize == keys.len()
}

/// Types Ctrl+C into whatever has the focus. Wait until the shortcut that led to it is let go
/// (`shortcut_held`): a key still held repeats, and would type over the selection.
pub fn send_copy() -> bool {
    let keys = ctrl_combo(windows::Win32::UI::Input::KeyboardAndMouse::VK_C, is_down);
    send_keys(&keys) as usize == keys.len()
}

/// Whether any key of a global shortcut (its key `vk`, or a modifier) is held down.
pub fn shortcut_held(vk: u16) -> bool {
    [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VIRTUAL_KEY(vk)].into_iter().any(is_down)
}

/// Keeps an app from opening its menu (or Start) when the Alt or Windows key of a global
/// shortcut is let go: the app never saw the shortcut's own key, so to it Alt was pressed
/// alone. A key that means nothing (0xE8) in between is enough.
pub fn mask_modifiers() {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    if [VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(is_down) {
        send_keys(&[(NOTHING, true), (NOTHING, false)]);
    }
}

/// The class of a window ("ConsoleWindowClass"), or nothing when Windows can't say.
pub fn class_name(hwnd: HWND) -> String {
    let mut class = [0u16; 128];
    let n = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClassNameW(hwnd, &mut class) };
    String::from_utf16_lossy(&class[..n.max(0) as usize])
}

/// Where the text cursor is in the front window, in screen pixels: the top-left and bottom of
/// the caret. `None` when the app has no Windows caret (many browsers and newer apps).
pub fn caret_position() -> Option<(i32, i32, i32)> {
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    let fg = foreground_window()?;
    unsafe {
        let thread = GetWindowThreadProcessId(fg, None);
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(thread, &mut info).ok()?;
        if info.hwndCaret.is_invalid() {
            return None;
        }
        let RECT { left, top, bottom, .. } = info.rcCaret;
        let mut top_left = POINT { x: left, y: top };
        let mut bottom_left = POINT { x: left, y: bottom };
        if !ClientToScreen(info.hwndCaret, &mut top_left).as_bool() || !ClientToScreen(info.hwndCaret, &mut bottom_left).as_bool() {
            return None;
        }
        Some((top_left.x, top_left.y, bottom_left.y))
    }
}

/// Moves the mouse pointer to (x, y), in screen pixels.
pub fn move_cursor(x: i32, y: i32) {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::SetCursorPos(x, y);
    }
}

/// The wheel turns for `notches` (positive scrolls down), one input per notch: some apps
/// read a big turn as a single notch.
pub fn wheel_inputs(notches: i32) -> Vec<INPUT> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT};
    // Windows counts a turn away from the user (scrolling up) as positive.
    let delta = if notches > 0 { -120i32 } else { 120 };
    (0..notches.unsigned_abs())
        .map(|_| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: delta as u32, dwFlags: MOUSEEVENTF_WHEEL, time: 0, dwExtraInfo: 0 },
            },
        })
        .collect()
}

/// Turns the mouse wheel `notches` over (x, y): the pointer moves there first, because
/// Windows scrolls whatever is under it.
pub fn send_wheel(x: i32, y: i32, notches: i32) -> bool {
    if notches == 0 {
        return true;
    }
    move_cursor(x, y);
    let inputs = wheel_inputs(notches);
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) as usize == inputs.len() }
}

pub fn cursor_position() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// The work area (screen minus taskbar) of the monitor at or nearest to (x, y), as left, top,
/// right, bottom in pixels, and that monitor's scale (DPI / 96).
pub fn work_area_at(x: i32, y: i32) -> (RECT, f32) {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let area = if GetMonitorInfoW(monitor, &mut info).as_bool() { info.rcWork } else { RECT { left: 0, top: 0, right: 1280, bottom: 720 } };
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        (area, dpi_x as f32 / 96.0)
    }
}

/// Where to put a `w` × `h` popup for a point of interest at (x, y) whose line ends at
/// `below_y`: just below it, or above it if there's no room below, and kept inside `area`.
pub fn place_popup(x: i32, y: i32, below_y: i32, w: i32, h: i32, area: RECT) -> (i32, i32) {
    let gap = 4;
    let mut top = below_y + gap;
    if top + h > area.bottom && y - gap - h >= area.top {
        top = y - gap - h;
    }
    let left = x.min(area.right - w).max(area.left);
    let top = top.min(area.bottom - h).max(area.top);
    (left, top)
}

/// The file name of the process that owns `hwnd`, for example `notepad.exe`.
pub fn process_name(hwnd: HWND) -> Option<String> {
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        if !ok {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit(['\\', '/']).next().map(str::to_string)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_V;

    #[test]
    fn ctrl_combo_releases_held_modifiers_first() {
        let keys = ctrl_combo(VK_V, |k| k == VK_SHIFT || k == VK_MENU);
        assert_eq!(keys, [(VK_SHIFT, false), (VK_MENU, false), (VK_CONTROL, true), (VK_V, true), (VK_V, false), (VK_CONTROL, false)]);
        assert_eq!(ctrl_combo(VK_V, |_| false).len(), 4);
    }

    #[test]
    fn a_wheel_turn_down_is_one_negative_input_per_notch() {
        let down = wheel_inputs(3);
        assert_eq!(down.len(), 3);
        assert_eq!(unsafe { down[0].Anonymous.mi.mouseData } as i32, -120);
        assert_eq!(unsafe { wheel_inputs(-2)[1].Anonymous.mi.mouseData } as i32, 120);
        assert!(wheel_inputs(0).is_empty());
    }

    #[test]
    fn popups_go_below_then_above_and_stay_on_screen() {
        let area = RECT { left: 0, top: 0, right: 1000, bottom: 800 };
        assert_eq!(place_popup(100, 100, 120, 300, 400, area), (100, 124), "below the line");
        assert_eq!(place_popup(100, 700, 720, 300, 400, area), (100, 296), "above when there's no room below");
        assert_eq!(place_popup(900, 100, 120, 300, 400, area), (700, 124), "pulled in from the right edge");
        assert_eq!(place_popup(100, 300, 320, 300, 900, area), (100, 0), "taller than the screen: top");
    }

    #[test]
    fn this_process_has_a_name() {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP};
        let hwnd = unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"), None, WS_POPUP, 0, 0, 1, 1, None, None, None, None).unwrap()
        };
        let name = process_name(hwnd).unwrap();
        assert!(name.to_ascii_lowercase().ends_with(".exe"), "{name}");
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}
