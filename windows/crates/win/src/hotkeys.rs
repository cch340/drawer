//! Global shortcuts with `RegisterHotKey`, which needs no special permission. Presses arrive
//! as `WM_HOTKEY` at the window passed in (see [`crate::instance`]), carrying the id that
//! [`HotKeys::action_for`] turns back into the tool's action.

use windows::Win32::Foundation::HWND;

/// A key and `RegisterHotKey` modifiers (`MOD_ALT` 1, `MOD_CONTROL` 2, `MOD_SHIFT` 4, `MOD_WIN` 8).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key {
    pub vk: u16,
    pub mods: u32,
}

/// The shortcuts registered for one window, each standing for an action `A`.
pub struct HotKeys<A> {
    hwnd: HWND,
    registered: Vec<(i32, A)>,
}

impl<A> HotKeys<A> {
    pub fn new(hwnd: HWND) -> Self {
        HotKeys { hwnd, registered: Vec::new() }
    }

    pub fn unregister_all(&mut self) {
        use windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
        for (id, _) in self.registered.drain(..) {
            unsafe {
                let _ = UnregisterHotKey(Some(self.hwnd), id);
            }
        }
    }
}

impl<A: Copy + PartialEq> HotKeys<A> {
    /// Replaces every registration with `wanted` (an action with no key is skipped). Ids
    /// follow the order of `wanted`, from 1. Returns the actions whose key another app or
    /// Windows already owns.
    pub fn register_all(&mut self, wanted: impl IntoIterator<Item = (A, Option<Key>)>) -> Vec<A> {
        use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey};
        self.unregister_all();
        let mut unavailable = Vec::new();
        for (i, (action, key)) in wanted.into_iter().enumerate() {
            let Some(key) = key else { continue };
            let id = i as i32 + 1;
            let mods = HOT_KEY_MODIFIERS(key.mods) | MOD_NOREPEAT;
            if unsafe { RegisterHotKey(Some(self.hwnd), id, mods, key.vk as u32) }.is_ok() {
                self.registered.push((id, action));
            } else {
                unavailable.push(action);
            }
        }
        unavailable
    }

    /// The action for a `WM_HOTKEY` id.
    pub fn action_for(&self, id: i32) -> Option<A> {
        self.registered.iter().find(|(i, _)| *i == id).map(|(_, a)| *a)
    }

    pub fn registered(&self, action: A) -> bool {
        self.registered.iter().any(|(_, r)| *r == action)
    }
}

impl<A> Drop for HotKeys<A> {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

/// A message-only window, for tests that need a window to register shortcuts against.
#[cfg(test)]
pub(crate) fn message_only_hwnd() -> HWND {
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE};
    unsafe {
        CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None)
            .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ctrl+Alt+Shift+F11, which nothing else is likely to own.
    const KEY: Key = Key { vk: 0x7A, mods: 1 | 2 | 4 };

    #[test]
    fn ids_follow_the_order_and_map_back() {
        let mut keys = HotKeys::new(message_only_hwnd());
        assert!(keys.register_all([('a', None), ('b', Some(KEY))]).is_empty());
        assert_eq!(keys.action_for(2), Some('b'), "skipped actions still use up an id");
        assert_eq!(keys.action_for(1), None);
        assert!(keys.registered('b') && !keys.registered('a'));
    }

    #[test]
    fn a_key_already_taken_is_reported() {
        let mut first = HotKeys::new(message_only_hwnd());
        let mut second = HotKeys::new(message_only_hwnd());
        let key = Key { vk: 0x7B /* F12 */, ..KEY };
        assert!(first.register_all([("x", Some(key))]).is_empty());
        assert_eq!(second.register_all([("x", Some(key))]), vec!["x"]);
        first.unregister_all();
        assert!(!first.registered("x"));
    }
}
