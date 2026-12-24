//! What has the keyboard focus in the app in front, through UI Automation: whether it's a
//! password field, so a text expander leaves it alone, or a terminal inside another app.

use std::cell::RefCell;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationValuePattern, UIA_ValuePatternId};

thread_local! {
    static AUTOMATION: RefCell<Option<IUIAutomation>> = const { RefCell::new(None) };
}

/// Whether the focused control is a password field. `false` when it can't be told (an app
/// without UI Automation, or one running as administrator).
pub fn focus_is_password() -> bool {
    // SAFETY: a plain UI Automation query.
    focused(|e| unsafe { e.CurrentIsPassword() }.is_ok_and(|b| b.as_bool())).unwrap_or(false)
}

/// Whether the focus is in xterm.js, the terminal inside VS Code and other apps made with
/// Electron. `false` when it can't be told.
pub fn focus_is_web_terminal() -> bool {
    // SAFETY: a plain UI Automation query.
    focused(|e| unsafe { e.CurrentClassName() }.is_ok_and(|c| c.to_string().contains("xterm"))).unwrap_or(false)
}

/// Whether the focus is on a web page itself (in Chrome, Edge, Firefox or an app made with
/// Electron) rather than in something to type in, so a paste would do nothing. `false` when it
/// can't be told. Only asked of web pages: other apps' answers aren't as reliable.
pub fn focus_is_read_only_page() -> bool {
    // SAFETY: plain UI Automation queries.
    focused(|e| unsafe {
        let web = e.CurrentFrameworkId().is_ok_and(|f| matches!(f.to_string().as_str(), "Chrome" | "Gecko"));
        web && e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).and_then(|v| v.CurrentIsReadOnly()).is_ok_and(|b| b.as_bool())
    })
    .unwrap_or(false)
}

fn focused<T>(ask: impl FnOnce(&IUIAutomationElement) -> T) -> Option<T> {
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
        // SAFETY: a plain UI Automation query.
        let element = unsafe { cell.as_ref()?.GetFocusedElement() }.ok()?;
        Some(ask(&element))
    })
}
