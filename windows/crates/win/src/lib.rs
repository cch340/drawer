//! Win32 helpers shared by Drawer's Windows tools. Nothing here knows about a particular tool
//! or UI framework: names a tool owns (its single-instance mutex, its link scheme, its
//! sign-in value) are passed in.

pub mod access;
pub mod apps;
pub mod clipboard;
pub mod clock;
pub mod combos;
pub mod console;
pub mod crypto;
pub mod drag;
pub mod dwm;
pub mod exclude;
pub mod files;
pub mod focus;
pub mod grab;
pub mod hotkeys;
pub mod http;
pub mod input;
pub mod instance;
pub mod keyhook;
pub mod png;
pub mod protect;
pub mod registry;
pub mod scheduler;
pub mod search;
pub mod shortcut;
pub mod text;
pub mod typing;
pub mod winkeys;

#[cfg(test)]
pub(crate) mod test_util {
    use std::path::PathBuf;

    /// Sets this process's COM security, which Windows allows once and only before other use of
    /// COM: every test that uses COM calls this first, as Drawer does when it starts.
    pub fn com_security() -> Result<(), String> {
        static SET: std::sync::LazyLock<Result<(), String>> = std::sync::LazyLock::new(crate::access::allow_com_calls_from_ordinary_apps);
        SET.clone()
    }

    /// A fresh, empty folder under `%TEMP%\drawer-win-tests`.
    pub fn tempdir() -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir()
            .join("drawer-win-tests")
            .join(format!("{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
