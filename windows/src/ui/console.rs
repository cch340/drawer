//! The binary uses the Windows GUI subsystem, so it has no console of its own. When it is
//! run from a terminal without redirection, attach to the parent's console so harness
//! output is visible. Redirected output (pipes, files) already works and is left alone.

use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};

pub fn attach() {
    unsafe {
        let has_stdout = GetStdHandle(STD_OUTPUT_HANDLE).map(|h| !h.is_invalid() && !h.0.is_null()).unwrap_or(false);
        if !has_stdout {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
