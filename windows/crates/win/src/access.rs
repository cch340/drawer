//! Working over apps that run as administrator, such as Task Manager. Windows keeps an ordinary
//! app from coming to the front over one, typing into it or watching its keys. An exe marked
//! `uiAccess` in its manifest (the permission screen readers use) may, if it's signed by a
//! certificate this PC trusts and is in a folder only administrators can change (Program
//! Files). These are the pieces Drawer uses to set that up: whether it has the permission,
//! putting the mark in a copy's manifest, and starting programs the way that needs.

use std::path::Path;
use windows::Win32::Foundation::{CloseHandle, FreeLibrary, HANDLE, HMODULE, WAIT_OBJECT_0};
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TokenUIAccess};
use windows::Win32::System::LibraryLoader::{
    BeginUpdateResourceW, EndUpdateResourceW, EnumResourceLanguagesW, LOAD_LIBRARY_AS_DATAFILE,
    LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW, UpdateResourceW,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcess, OpenProcessToken, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{RT_MANIFEST, SW_SHOWNORMAL};
use windows::core::{BOOL, HSTRING, PCWSTR, w};

/// Whether this process has the `uiAccess` permission (Windows granted what the manifest asked).
pub fn has_ui_access() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut value = 0u32;
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenUIAccess,
            Some(&mut value as *mut u32 as *mut _),
            std::mem::size_of::<u32>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && value != 0
    }
}

/// `manifest` with the `uiAccess` mark set to `on`. `None` if it has no mark to change.
pub fn with_ui_access(manifest: &str, on: bool) -> Option<String> {
    let (from, to) = if on { ("uiAccess=\"false\"", "uiAccess=\"true\"") } else { ("uiAccess=\"true\"", "uiAccess=\"false\"") };
    if manifest.contains(to) {
        return Some(manifest.to_string());
    }
    (manifest.matches(from).count() == 1).then(|| manifest.replacen(from, to, 1))
}

/// Replaces the manifest of the exe at `exe` (resource 1 of type `RT_MANIFEST`) with `manifest`,
/// in every language it's there in.
pub fn set_manifest(exe: &Path, manifest: &str) -> Result<(), String> {
    let path = HSTRING::from(exe.as_os_str());
    let languages = manifest_languages(&path)?;
    unsafe {
        let update = BeginUpdateResourceW(&path, false).map_err(|e| format!("couldn't open {} to change it: {e}", exe.display()))?;
        let mut result = Ok(());
        for &lang in &languages {
            if let Err(e) = UpdateResourceW(update, RT_MANIFEST, PCWSTR(1 as _), lang, Some(manifest.as_ptr() as *const _), manifest.len() as u32) {
                result = Err(format!("couldn't change the manifest: {e}"));
                break;
            }
        }
        let end = EndUpdateResourceW(update, result.is_err());
        result?;
        end.map_err(|e| format!("couldn't save {}: {e}", exe.display()))
    }
}

/// The languages manifest 1 is in (at least one: 0, neutral, when it has none yet).
fn manifest_languages(path: &HSTRING) -> Result<Vec<u16>, String> {
    unsafe extern "system" fn found(_: HMODULE, _: PCWSTR, _: PCWSTR, lang: u16, out: isize) -> BOOL {
        unsafe { (*(out as *mut Vec<u16>)).push(lang) };
        BOOL(1)
    }
    let mut languages: Vec<u16> = Vec::new();
    unsafe {
        let module = LoadLibraryExW(path, None, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE)
            .map_err(|e| format!("couldn't read the exe's resources: {e}"))?;
        let _ = EnumResourceLanguagesW(Some(module), RT_MANIFEST, PCWSTR(1 as _), Some(found), &mut languages as *mut _ as isize);
        let _ = FreeLibrary(module);
    }
    if languages.is_empty() {
        languages.push(0);
    }
    Ok(languages)
}

/// Starts `exe` with `args` as administrator (Windows asks first) and waits for it to finish.
/// Its exit code, or `Err(None)` if the person said no, `Err(Some(why))` if it couldn't start.
pub fn run_as_administrator(exe: &Path, args: &str) -> Result<u32, Option<String>> {
    let file = HSTRING::from(exe.as_os_str());
    let params = HSTRING::from(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            // ERROR_CANCELLED: the person chose No.
            return Err((e.code() != windows::core::HRESULT::from_win32(1223)).then(|| e.message()));
        }
        if info.hProcess.is_invalid() {
            return Err(Some("Windows didn't say whether it started".into()));
        }
        WaitForSingleObject(info.hProcess, u32::MAX);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        Ok(code)
    }
}

/// Starts `exe` with `args` the way Explorer would. An exe marked `uiAccess` has to be started
/// like this: `CreateProcess` (`std::process::Command`) refuses it.
pub fn start(exe: &Path, args: &str) -> Result<(), String> {
    let file = HSTRING::from(exe.as_os_str());
    let params = HSTRING::from(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        lpVerb: w!("open"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| e.message())
}

/// Waits (up to `ms` milliseconds) for process `pid` to end. True if it has, or was never there.
pub fn wait_for_exit(pid: u32, ms: u32) -> bool {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true };
        let ended = WaitForSingleObject(process, ms) == WAIT_OBJECT_0;
        let _ = CloseHandle(process);
        ended
    }
}

/// Lets ordinary processes reach this one with the messages Drawer relies on from them: links
/// from a second launch (`WM_COPYDATA`), theme changes, and Explorer's "the taskbar is back"
/// (so the tray icon returns after Explorer restarts). With `uiAccess` a process runs a step
/// above ordinary ones, and Windows drops those messages unless let through.
pub fn allow_messages_from_ordinary_apps() {
    use windows::Win32::UI::WindowsAndMessaging::{ChangeWindowMessageFilter, MSGFLT_ADD, RegisterWindowMessageW, WM_COPYDATA, WM_SETTINGCHANGE};
    unsafe {
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        for message in [WM_COPYDATA, WM_SETTINGCHANGE, taskbar_created] {
            if message != 0 {
                let _ = ChangeWindowMessageFilter(message, MSGFLT_ADD);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"<requestedExecutionLevel level="asInvoker" uiAccess="false" />"#;

    #[test]
    fn the_mark_is_switched_once() {
        let on = with_ui_access(MANIFEST, true).unwrap();
        assert_eq!(on, r#"<requestedExecutionLevel level="asInvoker" uiAccess="true" />"#);
        assert_eq!(with_ui_access(&on, true).unwrap(), on);
        assert_eq!(with_ui_access(&on, false).unwrap(), MANIFEST);
        assert_eq!(with_ui_access("<assembly />", true), None);
    }

    #[test]
    fn this_test_process_has_no_ui_access() {
        assert!(!has_ui_access());
    }

    #[test]
    fn waiting_for_a_process_that_isnt_there_returns_at_once() {
        // Process ids are multiples of 4; this one is never handed out.
        assert!(wait_for_exit(3, 10));
    }

    #[test]
    fn a_manifest_is_replaced_in_a_copy() {
        let dir = crate::test_util::tempdir();
        let copy = dir.join("copy.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &copy).unwrap();
        let manifest = "<?xml version=\"1.0\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"/>";
        set_manifest(&copy, manifest).unwrap();
        let path = HSTRING::from(copy.as_os_str());
        let languages = manifest_languages(&path).unwrap();
        assert!(!languages.is_empty());
        unsafe {
            use windows::Win32::System::LibraryLoader::{FindResourceExW, LoadResource, LockResource, SizeofResource};
            let module = LoadLibraryExW(&path, None, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE).unwrap();
            let found = FindResourceExW(Some(module), RT_MANIFEST, PCWSTR(1 as _), languages[0]);
            let size = SizeofResource(Some(module), found) as usize;
            let data = LockResource(LoadResource(Some(module), found).unwrap()) as *const u8;
            let read = std::str::from_utf8(std::slice::from_raw_parts(data, size)).unwrap().to_string();
            let _ = FreeLibrary(module);
            assert_eq!(read, manifest);
        }
    }
}
