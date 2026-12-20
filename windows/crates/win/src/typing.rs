//! Watching what's typed in every app, and typing into the app in front: what a text expander
//! needs (Typemark).
//!
//! [`watch`] starts a thread of its own with a low-level keyboard hook and a mouse hook. Each
//! key going down becomes a [`Typed`]: a character as the keyboard layout of the app in front
//! makes it, a Backspace, or a `Reset` when the text cursor may have moved (arrows, a click,
//! another window, a shortcut, an input method composing). The callback runs on that thread
//! and must be quick: Windows drops a hook that keeps it waiting. It returns true to keep the
//! key from the app (the last key of an abbreviation, typed again or replaced afterwards).
//!
//! [`type_text`] and [`press`] type into whatever has the focus. Their keys carry
//! [`OWN_INPUT`], so the watcher never sees them as typing.

use std::cell::RefCell;
use std::sync::mpsc;
use std::thread::JoinHandle;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, ToUnicodeEx, VIRTUAL_KEY, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT,
    VK_LWIN, VK_MENU, VK_PROCESSKEY, VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HHOOK, KBDLLHOOKSTRUCT, MSG,
    PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_XBUTTONDOWN,
};

/// Marks the keys [`type_text`] and [`press`] send (their `dwExtraInfo`), so the watcher
/// skips them. "TYMK".
pub const OWN_INPUT: usize = 0x5459_4D4B;

/// One key going down, as the watcher understood it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Typed {
    /// A character. Enter is `'\n'`, Tab `'\t'`. `vk` is the key, to type it again.
    Char { ch: char, vk: u16 },
    Backspace,
    /// The text cursor may have moved, or the text changed in a way that isn't followed.
    Reset,
}

type Handler = Box<dyn FnMut(Typed, isize) -> bool>;

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
    /// The window keys last went to; another one means a reset.
    static LAST_WINDOW: RefCell<isize> = const { RefCell::new(0) };
}

/// The running watcher; dropping it removes the hooks and ends its thread.
pub struct Watcher {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // SAFETY: a plain message to a thread that runs a message loop until WM_QUIT.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Starts watching. `on_key` gets each [`Typed`] and the window in front (its HWND as a
/// number); returning true keeps that key from the app.
pub fn watch(on_key: impl FnMut(Typed, isize) -> bool + Send + 'static) -> Result<Watcher, String> {
    let (ready, started) = mpsc::channel::<Result<u32, String>>();
    let thread = std::thread::Builder::new()
        .name("typing watcher".into())
        .spawn(move || {
            HANDLER.with(|h| *h.borrow_mut() = Some(Box::new(on_key)));
            // SAFETY: low-level hooks need no module or thread; the procs have the right signatures.
            let hooks = unsafe { (SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0), SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0)) };
            let (keyboard, mouse) = match hooks {
                (Ok(k), Ok(m)) => (k, m),
                (k, m) => {
                    for hook in [k.ok(), m.ok()].into_iter().flatten() {
                        unhook(hook);
                    }
                    let _ = ready.send(Err("couldn't watch the keyboard".into()));
                    return;
                }
            };
            // SAFETY: plain query.
            let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
            let mut msg = MSG::default();
            // SAFETY: this thread's own message loop, which the hooks need; WM_QUIT ends it.
            unsafe {
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            unhook(keyboard);
            unhook(mouse);
            HANDLER.with(|h| *h.borrow_mut() = None);
        })
        .map_err(|e| format!("couldn't start watching the keyboard: {e}"))?;
    match started.recv() {
        Ok(Ok(thread_id)) => Ok(Watcher { thread_id, thread: Some(thread) }),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("couldn't watch the keyboard".into()),
    }
}

fn unhook(hook: HHOOK) {
    // SAFETY: the handle came from SetWindowsHookExW on this thread.
    unsafe {
        let _ = UnhookWindowsHookEx(hook);
    }
}

fn held(vk: VIRTUAL_KEY) -> bool {
    // SAFETY: plain state query.
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

/// Calls the handler; true means keep the key from the app.
fn deliver(typed: Typed, window: isize) -> bool {
    HANDLER.with(|h| h.borrow_mut().as_mut().is_some_and(|handler| handler(typed, window)))
}

/// Keys that change nothing by themselves.
fn is_modifier(vk: u16) -> bool {
    [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_MENU, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN, VK_CAPITAL]
        .iter()
        .any(|k| k.0 == vk)
        // Num Lock, Scroll Lock.
        || vk == 0x90
        || vk == 0x91
}

/// What a key means, before the layout is asked: `Some` decides it, `None` means translate it.
pub fn classify(vk: u16, ctrl: bool, alt: bool, win: bool) -> Option<Option<Typed>> {
    if is_modifier(vk) {
        return Some(None);
    }
    if vk == VK_PROCESSKEY.0 {
        // An input method is composing: what ends up typed isn't known here.
        return Some(Some(Typed::Reset));
    }
    // Ctrl+Alt is AltGr on many layouts (it types @, €, {…); either alone, or Win, is a shortcut.
    if win || ctrl != alt {
        return Some(Some(Typed::Reset));
    }
    match VIRTUAL_KEY(vk) {
        VK_BACK if !ctrl => Some(Some(Typed::Backspace)),
        VK_RETURN => Some(Some(Typed::Char { ch: '\n', vk })),
        VK_TAB => Some(Some(Typed::Char { ch: '\t', vk })),
        VK_SPACE if !ctrl => Some(Some(Typed::Char { ch: ' ', vk })),
        _ => None,
    }
}

/// The character `vk` types in the layout of the app in front, with Shift, Caps Lock and
/// AltGr as they are now. Dead keys and keys that type nothing give `None`.
fn translate(vk: u16, scan: u32, window: HWND, altgr: bool) -> Option<char> {
    let mut state = [0u8; 256];
    let shift = held(VK_SHIFT);
    if shift {
        state[VK_SHIFT.0 as usize] = 0x80;
        state[VK_LSHIFT.0 as usize] = 0x80;
    }
    // SAFETY: plain state query (its low bit is the toggle).
    if unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1 != 0 {
        state[VK_CAPITAL.0 as usize] = 0x01;
    }
    if altgr {
        state[VK_CONTROL.0 as usize] = 0x80;
        state[VK_MENU.0 as usize] = 0x80;
        state[VK_RMENU.0 as usize] = 0x80;
        state[VK_LCONTROL.0 as usize] = 0x80;
    }
    let mut buf = [0u16; 8];
    // SAFETY: plain queries; flag 4 leaves the keyboard's dead-key state alone, so typing
    // accents still works in the app (Windows 10 1607 and later).
    let n = unsafe {
        let thread = GetWindowThreadProcessId(window, None);
        let layout = GetKeyboardLayout(thread);
        ToUnicodeEx(vk as u32, scan, &state, &mut buf, 4, Some(layout))
    };
    if n < 1 {
        return None;
    }
    let ch = char::decode_utf16(buf[..n as usize].iter().copied()).next()?.ok()?;
    (!ch.is_control()).then_some(ch)
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        // SAFETY: for WH_KEYBOARD_LL, lparam points at a KBDLLHOOKSTRUCT for this call.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if info.dwExtraInfo != OWN_INPUT {
            // SAFETY: plain query.
            let window = unsafe { GetForegroundWindow() };
            let id = window.0 as isize;
            let moved = LAST_WINDOW.with(|w| std::mem::replace(&mut *w.borrow_mut(), id) != id);
            if moved {
                deliver(Typed::Reset, id);
            }
            let vk = info.vkCode as u16;
            let (ctrl, alt, win) = (held(VK_CONTROL), held(VK_MENU), held(VK_LWIN) || held(VK_RWIN));
            let typed = match classify(vk, ctrl, alt, win) {
                Some(decided) => decided,
                None => Some(match translate(vk, info.scanCode, window, ctrl && alt) {
                    Some(ch) => Typed::Char { ch, vk },
                    // Arrows, Home, Delete, F-keys, Esc…; a dead key types nothing yet.
                    None if is_dead_key(vk) => return next(code, wparam, lparam),
                    None => Typed::Reset,
                }),
            };
            if let Some(typed) = typed
                && deliver(typed, id)
            {
                return LRESULT(1);
            }
        }
    }
    next(code, wparam, lparam)
}

/// Keys that type a character on most layouts (letters, digits, punctuation): when one types
/// nothing, it's a dead key waiting for the next.
fn is_dead_key(vk: u16) -> bool {
    matches!(vk, 0x30..=0x39 | 0x41..=0x5A | 0xBA..=0xC0 | 0xDB..=0xDF | 0xE2)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wparam.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
        // SAFETY: plain query.
        let id = unsafe { GetForegroundWindow() }.0 as isize;
        deliver(Typed::Reset, id);
    }
    next(code, wparam, lparam)
}

fn next(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: passes the event on unchanged, as every hook must.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

// ---- typing ----

fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: OWN_INPUT } },
    }
}

/// The key presses that type `text`: each character as itself (any language, emoji), a
/// line break as Enter and a tab as Tab.
pub fn text_inputs(text: &str) -> Vec<INPUT> {
    let mut inputs = Vec::with_capacity(text.len() * 2);
    for ch in text.chars() {
        match ch {
            '\r' => {}
            '\n' => inputs.extend([key(VK_RETURN.0, 0, KEYBD_EVENT_FLAGS(0)), key(VK_RETURN.0, 0, KEYEVENTF_KEYUP)]),
            '\t' => inputs.extend([key(VK_TAB.0, 0, KEYBD_EVENT_FLAGS(0)), key(VK_TAB.0, 0, KEYEVENTF_KEYUP)]),
            _ => {
                let mut units = [0u16; 2];
                for unit in ch.encode_utf16(&mut units) {
                    inputs.extend([key(0, *unit, KEYEVENTF_UNICODE), key(0, *unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]);
                }
            }
        }
    }
    inputs
}

fn send(inputs: &[INPUT]) -> bool {
    if inputs.is_empty() {
        return true;
    }
    // SAFETY: well-formed keyboard inputs.
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

/// Types `text` into whatever has the focus.
pub fn type_text(text: &str) -> bool {
    send(&text_inputs(text))
}

/// Presses `vk` `times` times (Backspace, Left…).
pub fn press(vk: u16, times: usize) -> bool {
    // Arrows, Home, End, Delete are extended keys; some apps need the flag.
    let extended = matches!(vk, 0x21..=0x28 | 0x2D | 0x2E);
    let flags = if extended { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    let inputs: Vec<INPUT> = (0..times).flat_map(|_| [key(vk, 0, flags), key(vk, 0, flags | KEYEVENTF_KEYUP)]).collect();
    send(&inputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_sorted_before_the_layout_is_asked() {
        let a = 0x41;
        assert_eq!(classify(a, false, false, false), None, "a letter: ask the layout");
        assert_eq!(classify(a, true, false, false), Some(Some(Typed::Reset)), "Ctrl+A is a shortcut");
        assert_eq!(classify(a, false, true, false), Some(Some(Typed::Reset)), "Alt+A too");
        assert_eq!(classify(a, true, true, false), None, "Ctrl+Alt is AltGr");
        assert_eq!(classify(a, false, false, true), Some(Some(Typed::Reset)), "Win+A");
        assert_eq!(classify(VK_SHIFT.0, false, false, false), Some(None), "Shift alone types nothing");
        assert_eq!(classify(VK_BACK.0, false, false, false), Some(Some(Typed::Backspace)));
        assert_eq!(classify(VK_BACK.0, true, false, false), Some(Some(Typed::Reset)), "Ctrl+Backspace deletes a word");
        assert_eq!(classify(VK_RETURN.0, false, false, false), Some(Some(Typed::Char { ch: '\n', vk: VK_RETURN.0 })));
        assert_eq!(classify(VK_PROCESSKEY.0, false, false, false), Some(Some(Typed::Reset)), "an input method");
    }

    #[test]
    fn typed_text_is_unicode_with_enter_and_tab_as_keys() {
        let inputs = text_inputs("a😀\r\n\tb");
        // a: 2, 😀: two UTF-16 units × 2, Enter: 2, Tab: 2, b: 2 (the \r is dropped).
        assert_eq!(inputs.len(), 12);
        // SAFETY: reading back what was built as keyboard input.
        let ki = |i: usize| unsafe { inputs[i].Anonymous.ki };
        assert_eq!((ki(0).wScan, ki(0).dwFlags), ('a' as u16, KEYEVENTF_UNICODE));
        assert_eq!(ki(1).dwFlags, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
        assert_eq!(ki(6).wVk, VK_RETURN);
        assert_eq!(ki(8).wVk, VK_TAB);
        assert!((0..inputs.len()).all(|i| ki(i).dwExtraInfo == OWN_INPUT), "the watcher skips them");
    }
}
