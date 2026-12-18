//! Watching the keyboard everywhere for a moment (`WH_KEYBOARD_LL`): Clipmark's paste in
//! order needs to know when a paste happened in another app, so it can put the next row on
//! the clipboard. The hook is installed only while that runs and removed straight after; it
//! sees keys, passes every one on unchanged, and ignores keys typed by programs (Clipmark's
//! own Ctrl+V included).
//!
//! The hook runs on the thread that installed it, from that thread's message loop (winit's),
//! so the callback must be quick: it only posts an event.

use std::cell::RefCell;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// What the hook reports.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HookKey {
    /// Ctrl+V was pressed and its V released (a paste happened).
    Paste,
    /// Esc was pressed.
    Escape,
}

type Handler = Box<dyn Fn(HookKey)>;

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
}

/// The installed hook; dropping it removes it.
pub struct KeyHook(HHOOK);

impl Drop for KeyHook {
    fn drop(&mut self) {
        // SAFETY: the handle came from SetWindowsHookExW on this thread.
        unsafe {
            let _ = UnhookWindowsHookEx(self.0);
        }
        HANDLER.with(|h| *h.borrow_mut() = None);
    }
}

/// Starts watching for pastes and Esc on this thread (which must run a message loop).
pub fn install(on_key: impl Fn(HookKey) + 'static) -> Result<KeyHook, String> {
    HANDLER.with(|h| *h.borrow_mut() = Some(Box::new(on_key)));
    // SAFETY: a low-level hook needs no module or thread; `hook_proc` has the right signature.
    let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) }.map_err(|e| format!("couldn't watch the keyboard: {e}"))?;
    Ok(KeyHook(hook))
}

/// What a key event means: a V let go while Ctrl is held is a paste; Esc going down stops.
/// Keys a program typed (`injected`) mean nothing.
pub fn classify(vk: u32, down: bool, injected: bool, ctrl_held: bool) -> Option<HookKey> {
    const VK_V: u32 = 0x56;
    if injected {
        return None;
    }
    match (vk, down) {
        (VK_V, false) if ctrl_held => Some(HookKey::Paste),
        (v, true) if v == VK_ESCAPE.0 as u32 => Some(HookKey::Escape),
        _ => None,
    }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_KEYBOARD_LL, lparam points at a KBDLLHOOKSTRUCT for this call.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let message = wparam.0 as u32;
        let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
        let up = matches!(message, WM_KEYUP | WM_SYSKEYUP);
        if down || up {
            let injected = info.flags.0 & LLKHF_INJECTED.0 != 0;
            // SAFETY: plain state query.
            let ctrl = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } < 0;
            if let Some(key) = classify(info.vkCode, down, injected, ctrl) {
                HANDLER.with(|h| {
                    if let Some(handler) = h.borrow().as_ref() {
                        handler(key);
                    }
                });
            }
        }
    }
    // SAFETY: passes the event on unchanged, as every hook must.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paste_is_ctrl_v_let_go() {
        assert_eq!(classify(0x56, false, false, true), Some(HookKey::Paste));
        assert_eq!(classify(0x56, true, false, true), None, "not on the way down");
        assert_eq!(classify(0x56, false, false, false), None, "V alone types a v");
        assert_eq!(classify(0x56, false, true, true), None, "Clipmark's own typed Ctrl+V");
        assert_eq!(classify(0x1B, true, false, false), Some(HookKey::Escape));
        assert_eq!(classify(0x1B, false, false, false), None);
    }
}
