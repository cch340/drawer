//! Watching for shortcuts pressed in any app (Ctrl+C, Win+D, F5), so a screen recording can show
//! them. What's typed is never reported: a key counts only with Ctrl, Alt or Win held, or when
//! it's a function key. Keys are passed on unchanged, and the hook lasts only as long as the
//! [`Watcher`].

use crate::shortcut::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, Shortcut};
use std::cell::RefCell;
use std::sync::mpsc;
use std::thread::JoinHandle;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LMENU, VK_LWIN, VK_RMENU, VK_RWIN, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

type Handler = Box<dyn FnMut(Shortcut)>;

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
}

/// Watches until it's dropped.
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

/// Which keys are held, as the hook sees them.
#[derive(Clone, Copy, Default, Debug)]
pub struct Held {
    pub ctrl: bool,
    pub alt: bool,
    /// The right Alt key: with Ctrl it's AltGr, which types characters.
    pub right_alt: bool,
    pub shift: bool,
    pub win: bool,
}

/// The shortcut a key going down makes, or `None` when it's typing (or a modifier alone).
pub fn classify(vk: u16, held: Held) -> Option<Shortcut> {
    let modifier = matches!(vk, 0x10..=0x12 | 0x14 | 0x5B | 0x5C | 0x90 | 0x91 | 0xA0..=0xA5);
    let alt_gr = held.right_alt && held.ctrl && !held.win;
    if modifier || alt_gr {
        return None;
    }
    let mods = [(held.ctrl, MOD_CONTROL), (held.alt, MOD_ALT), (held.shift, MOD_SHIFT), (held.win, MOD_WIN)]
        .into_iter()
        .filter(|(on, _)| *on)
        .fold(0, |all, (_, m)| all | m);
    let function = (0x70..=0x87).contains(&vk);
    (function || mods & (MOD_CONTROL | MOD_ALT | MOD_WIN) != 0).then(|| Shortcut::new(vk, mods))
}

/// Starts watching, on a thread of its own. `on_shortcut` runs there and must be quick.
pub fn watch(on_shortcut: impl FnMut(Shortcut) + Send + 'static) -> Result<Watcher, String> {
    let (ready, started) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("shortcut watcher".into())
        .spawn(move || {
            HANDLER.with(|h| *h.borrow_mut() = Some(Box::new(on_shortcut)));
            // SAFETY: a low-level hook needs no module or thread; `hook` has the right signature.
            let Ok(installed) = (unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) }) else { return };
            // SAFETY: plain query.
            let _ = ready.send(unsafe { GetCurrentThreadId() });
            let mut msg = MSG::default();
            // SAFETY: this thread's own message loop, which the hook needs; WM_QUIT ends it.
            unsafe {
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    DispatchMessageW(&msg);
                }
                let _ = UnhookWindowsHookEx(installed);
            }
        })
        .map_err(|e| e.to_string())?;
    match started.recv() {
        Ok(thread_id) => Ok(Watcher { thread_id, thread: Some(thread) }),
        Err(_) => Err("couldn't watch for shortcuts".into()),
    }
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        // SAFETY: for WH_KEYBOARD_LL, lparam points at a KBDLLHOOKSTRUCT for this call.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if info.flags.0 & LLKHF_INJECTED.0 == 0 {
            // SAFETY: plain state query.
            let down = |vk: VIRTUAL_KEY| unsafe { GetAsyncKeyState(vk.0 as i32) } < 0;
            let held = Held {
                ctrl: down(VK_CONTROL),
                alt: down(VK_LMENU) || down(VK_RMENU),
                right_alt: down(VK_RMENU),
                shift: down(VK_SHIFT),
                win: down(VK_LWIN) || down(VK_RWIN),
            };
            if let Some(shortcut) = classify(info.vkCode as u16, held) {
                HANDLER.with(|h| {
                    if let Some(handler) = h.borrow_mut().as_mut() {
                        handler(shortcut);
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
    fn typing_is_never_reported() {
        let shift = Held { shift: true, ..Default::default() };
        // AltGr is Ctrl with the right Alt: it types € or @ on many layouts.
        let alt_gr = Held { ctrl: true, alt: true, right_alt: true, ..Default::default() };
        for vk in (0x20..=0x5A).chain(0xBA..=0xE2).chain([0x08, 0x09, 0x0D, 0x1B]) {
            for held in [Held::default(), shift, alt_gr] {
                assert_eq!(classify(vk, held), None, "{vk:#x} {held:?}");
            }
        }
    }

    #[test]
    fn shortcuts_are() {
        let ctrl = Held { ctrl: true, ..Default::default() };
        assert_eq!(classify(0x43, ctrl), Some(Shortcut::new(0x43, MOD_CONTROL)));
        assert_eq!(classify(0x74, Held::default()), Some(Shortcut::new(0x74, 0)), "F5 alone");
        assert_eq!(classify(0x53, Held { win: true, shift: true, ..Default::default() }), Some(Shortcut::new(0x53, MOD_WIN | MOD_SHIFT)));
        assert_eq!(classify(0xA2, ctrl), None, "Ctrl itself");
    }
}
