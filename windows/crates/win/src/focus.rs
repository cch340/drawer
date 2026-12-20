//! What has the keyboard focus in the app in front, through UI Automation: whether it's a
//! password field, so a text expander leaves it alone.

use std::cell::RefCell;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};

thread_local! {
    static AUTOMATION: RefCell<Option<IUIAutomation>> = const { RefCell::new(None) };
}

/// Whether the focused control is a password field. `false` when it can't be told (an app
/// without UI Automation, or one running as administrator).
pub fn focus_is_password() -> bool {
    AUTOMATION.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.is_none() {
            // SAFETY: COM on this thread; it's fine if it was set up already (by winit, say).
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            // SAFETY: creating the system's UI Automation object.
            *cell = unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok();
        }
        let Some(automation) = cell.as_ref() else { return false };
        // SAFETY: plain UI Automation queries.
        unsafe { automation.GetFocusedElement().and_then(|e| e.CurrentIsPassword()).is_ok_and(|b| b.as_bool()) }
    })
}
