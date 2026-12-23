//! A stand-in for the real Drawer, so installing, updating and uninstalling can be tried for real
//! beside the Drawer you use: `windows/scripts/check-installer.ps1` does. With `DRAWER_SANDBOX` set
//! to a folder, everything has another name (the single-instance names, the registry keys), Program
//! Files is a folder in there, nothing asks for an administrator, and what runs is only a message
//! window: no tray icon, tools, shortcuts or keyboard hooks.
//!
//! Only in debug builds: in the Drawer people run, none of this can be switched on.

use crate::{install, migrate, updates};
use std::path::PathBuf;

/// The sandbox's folder, when there is one.
pub fn dir() -> Option<PathBuf> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var_os("DRAWER_SANDBOX").map(PathBuf::from).filter(|d| d.is_absolute())
}

/// `DRAWER_SANDBOX_<name>`, in a sandbox only.
pub fn value(name: &str) -> Option<String> {
    dir()?;
    std::env::var(format!("DRAWER_SANDBOX_{name}")).ok()
}

/// `%APPDATA%`, or the sandbox's own.
pub fn roaming() -> Option<PathBuf> {
    dir().map(|d| d.join("Roaming")).or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
}

/// `%LOCALAPPDATA%`, or the sandbox's own.
pub fn local() -> Option<PathBuf> {
    dir().map(|d| d.join("Local")).or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
}

pub fn mutex() -> &'static str {
    if dir().is_some() { r"Local\DrawerSandbox.SingleInstance" } else { migrate::MUTEX }
}

pub fn window_class() -> &'static str {
    if dir().is_some() { "DrawerSandboxMessageWindow" } else { migrate::WINDOW_CLASS }
}

/// The root of this person's registry values: `HKCU\Software`.
pub fn software() -> &'static str {
    if dir().is_some() { r"Software\DrawerSandbox" } else { drawer_win::registry::SOFTWARE }
}

fn log(line: &str) {
    use std::io::Write;
    let Some(file) = dir().map(|d| d.join("log.txt")) else { return };
    // The script may be reading it.
    for _ in 0..50 {
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
            let _ = writeln!(file, "{line}");
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Runs in the real Drawer's place until it's told to quit (two minutes at most). Writes
/// `started <exe> <its size>` to `log.txt`; with a file `update-now` there, updates itself first.
pub fn run(args: &[String]) -> i32 {
    use drawer_win::instance::{self, Instance, ShellMessage};
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG, PostQuitMessage};
    if let Some(pid) = install::after_pid(args) {
        drawer_win::access::wait_for_exit(pid, 15_000);
    }
    let _guard = match instance::acquire(mutex()) {
        Instance::Primary(guard) => guard,
        Instance::Secondary => {
            instance::forward_to_primary(window_class(), None);
            return 0;
        }
    };
    let Ok(exe) = std::env::current_exe() else { return 1 };
    install::settle_in(&exe);
    log(&format!("started {} {}", exe.display(), std::fs::metadata(&exe).map_or(0, |m| m.len())));
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(120));
        std::process::exit(3);
    });
    let _window = instance::create_message_window(window_class(), "Drawer sandbox", |message| match message {
        ShellMessage::Quit => unsafe { PostQuitMessage(0) },
        ShellMessage::AlreadyRunning => log("opened again"),
        _ => {}
    });
    if dir().is_some_and(|d| std::fs::remove_file(d.join("update-now")).is_ok()) {
        // On a thread of its own, as in the real one: the window has to go on answering.
        std::thread::spawn(|| match updates::check().and_then(|offer| offer.ok_or("nothing newer".into())).and_then(|offer| updates::download(&offer, |_| {})) {
            Err(why) => log(&format!("no update: {why}")),
            Ok(staged) => match install::update(&staged) {
                Ok(()) => std::process::exit(0),
                Err(why) => log(&format!("not installed: {why:?}")),
            },
        });
    }
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    log("quit");
    0
}
