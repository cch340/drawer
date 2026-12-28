//! Installing Drawer in Program Files with the permission to work over apps that run as
//! administrator, such as Task Manager (`drawer_win::access`). Settings › General › Permissions
//! starts `Drawer.exe --set-up-access` as administrator (Windows asks once); that copy:
//!
//! 1. copies the exe to `C:\Program Files\Drawer\Drawer.new.exe` and marks its manifest
//!    `uiAccess="true"`,
//! 2. signs it with a certificate made here and trusted by this PC, then deletes the
//!    certificate's private key, so nothing else can ever be signed with it (until then the
//!    key is in the PC's own store, which only administrators can use, and can't be exported),
//! 3. puts it in place as `Drawer.exe` (a copy still running there is renamed aside and
//!    deleted at the next restart of Windows),
//! 4. adds Drawer to the Start menu, and to Windows' list of installed apps.
//!
//! The Drawer that asked then starts the installed copy (`--after` its process id, so the new
//! one waits for it to quit) and quits. The installed copy moves "Open at login" to itself and
//! removes the old copy in `%LOCALAPPDATA%\Programs\Drawer`, which is where `Drawer-Setup.exe`
//! (`windows/installer/drawer.iss`) installs it. So there's only ever one.
//!
//! Also here: putting a downloaded update in place (`update`), and uninstalling the copy in
//! Program Files (`--uninstall`). Setup's own uninstaller removes the other one, and has Drawer
//! take back what it changed for this person (`--forget`).

use crate::sandbox;
use drawer_win::access;
use drawer_win::registry::{self, Hive};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

pub const SET_UP_FLAG: &str = "--set-up-access";
pub const AFTER_FLAG: &str = "--after";
const REPORT_FLAG: &str = "--report";
/// Quits the running Drawer and waits for it: exit code 0 once none is running. For Setup.
pub const QUIT_FLAG: &str = "--quit";
/// As administrator: installs the checked download in the folder that follows.
pub const UPDATE_FLAG: &str = "--install-update";
/// What Windows' list of installed apps runs for the copy in Program Files.
pub const UNINSTALL_FLAG: &str = "--uninstall";
/// As administrator: the part of uninstalling that needs one.
pub const REMOVE_FLAG: &str = "--remove-installed";
/// Takes back what Drawer changed for this person; with `--data`, deletes what it kept too.
pub const FORGET_FLAG: &str = "--forget";
/// The uninstaller `Drawer-Setup.exe` leaves beside its copy, and its entry in the list of
/// installed apps. The id is in `installer/drawer.iss` too, and never changes.
const SETUP_UNINSTALLER: &str = "unins000.exe";
const SETUP_ID: &str = "{6B1F4C0A-2D7E-4B59-9C35-8E0D5A7F31C2}";
const INSTALLED_APPS: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
/// Long enough for a recording that's still running to be saved.
const QUIT_WAIT: u32 = 120_000;
const MANIFEST: &str = include_str!("../assets/drawer.manifest");
/// The subject of the signing certificate; older ones with it are removed at each install.
const CERT_SUBJECT: &str = "CN=Drawer (signed on this PC)";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `C:\Program Files\Drawer`.
pub fn install_dir() -> Option<PathBuf> {
    if let Some(sandbox) = sandbox::dir() {
        return Some(sandbox.join(r"ProgramFiles\Drawer"));
    }
    std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("Drawer"))
}

/// `C:\Program Files\Drawer\Drawer.exe`.
pub fn installed_exe() -> Option<PathBuf> {
    install_dir().map(|d| d.join("Drawer.exe"))
}

/// Whether `exe` is the copy in Program Files.
pub fn is_installed_copy(exe: &Path) -> bool {
    installed_exe().is_some_and(|i| same_path(&i, exe))
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str().to_string_lossy().eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())
}

/// The Start menu entry, for everyone on this PC.
fn start_menu_shortcut() -> Option<PathBuf> {
    if let Some(sandbox) = sandbox::dir() {
        return Some(sandbox.join("Drawer for everyone.lnk"));
    }
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\Drawer.lnk"))
}

/// The copy `Drawer-Setup.exe` and earlier versions installed: `%LOCALAPPDATA%\Programs\Drawer`.
fn old_install_dir() -> Option<PathBuf> {
    sandbox::local().map(|p| p.join(r"Programs\Drawer"))
}

/// Drawer's entry in Windows' list of installed apps, for the copy in Program Files.
fn installed_apps_entry() -> (Hive, String) {
    match sandbox::dir() {
        Some(_) => (Hive::User, r"Software\DrawerSandbox\Installed".into()),
        None => (Hive::Machine, format!(r"{INSTALLED_APPS}\Drawer")),
    }
}

/// The process id after `--after`, if given.
pub fn after_pid(args: &[String]) -> Option<u32> {
    args.iter().position(|a| a == AFTER_FLAG).and_then(|i| args.get(i + 1)).and_then(|p| p.parse().ok())
}

// ---- the copy that asks (not administrator) ----

/// Runs the install as administrator and waits for it. `Err(None)`: the person said no.
/// Blocks: call it on a worker thread.
pub fn set_up_as_administrator() -> Result<(), Option<String>> {
    as_administrator(SET_UP_FLAG)
}

/// Runs this exe as administrator with `args` and waits for it. Its report when it fails.
fn as_administrator(args: &str) -> Result<(), Option<String>> {
    let exe = std::env::current_exe().map_err(|e| Some(e.to_string()))?;
    let report = std::env::temp_dir().join(format!("drawer-set-up-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&report);
    let args = format!("{args} {REPORT_FLAG} \"{}\"", report.display());
    let code = if sandbox::dir().is_some() {
        std::process::Command::new(&exe).raw_arg(&args).status().map_err(|e| Some(e.to_string()))?.code().unwrap_or(1) as u32
    } else {
        access::run_as_administrator(&exe, &args)?
    };
    let why = std::fs::read_to_string(&report).ok();
    let _ = std::fs::remove_file(&report);
    match code {
        0 => Ok(()),
        _ => Err(Some(why.filter(|w| !w.trim().is_empty()).unwrap_or_else(|| format!("the install stopped (code {code})")))),
    }
}

/// Starts the installed copy, which waits for this one to quit.
pub fn start_installed() -> Result<(), String> {
    let exe = installed_exe().ok_or("no Program Files folder")?;
    access::start(&exe, &format!("{AFTER_FLAG} {}", std::process::id()))
}

/// At every start. An installed copy makes "Open at login" start it. The one in Program Files
/// removes the one in `%LOCALAPPDATA%`. After an update, what was there before is deleted.
pub fn settle_in(exe: &Path) {
    let everyones = is_installed_copy(exe);
    let old = old_install_dir();
    let own = old.as_ref().is_some_and(|d| same_path(&d.join("Drawer.exe"), exe));
    let software = sandbox::software();
    if (everyones || own) && registry::run_value_exists_in(software, crate::migrate::RUN_VALUE) || crate::migrate::sign_in_lacks_flag(software, exe) {
        let _ = crate::migrate::set_sign_in(software, exe, true);
    }
    if let Some(waiting) = crate::updates::waiting_dir() {
        clear_download(&waiting);
    }
    if everyones && let Some(old) = old {
        let uninstaller = old.join(SETUP_UNINSTALLER);
        let old_exe = old.join("Drawer.exe");
        if uninstaller.exists() {
            // Takes its Start menu and installed apps entries along. /HANDOVER: nothing else.
            let _ = std::process::Command::new(&uninstaller).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/HANDOVER"]).spawn();
        } else {
            let _ = std::fs::remove_file(&old_exe);
            // Only if it's empty.
            let _ = std::fs::remove_dir(&old);
        }
    } else if let Some(dir) = exe.parent() {
        remove_set_aside(dir);
        let entry = setup_entry();
        if own && registry::read_string(&entry, Some("DisplayVersion")).is_some_and(|v| v != env!("CARGO_PKG_VERSION")) {
            let _ = registry::write_string(&entry, Some("DisplayVersion"), env!("CARGO_PKG_VERSION"));
        }
    }
}

/// The entry `Drawer-Setup.exe` made in this person's list of installed apps.
fn setup_entry() -> String {
    let id = if sandbox::dir().is_some() { "DrawerSandbox" } else { SETUP_ID };
    format!(r"{INSTALLED_APPS}\{id}_is1")
}

/// Deletes a download that's been installed (or never was): only the files `updates` puts there.
fn clear_download(dir: &Path) {
    for name in [crate::updates::EXE_FILE, crate::updates::LIST_FILE] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    let _ = std::fs::remove_dir(dir);
}

// ---- updating ----

/// Puts the download in `dir` in this copy's place and starts it: it waits for this one to quit.
/// `Err(None)`: the person said no to Windows. Blocks.
pub fn update(dir: &Path) -> Result<(), Option<String>> {
    let exe = std::env::current_exe().map_err(|e| Some(e.to_string()))?;
    if is_installed_copy(&exe) {
        as_administrator(&format!("{UPDATE_FLAG} \"{}\"", dir.display()))?;
        return start_installed().map_err(Some);
    }
    let fresh = exe.with_file_name("Drawer.new.exe");
    crate::updates::copy_checked(dir, &fresh)?;
    if let Err(why) = put_in_place(&fresh, &exe) {
        let _ = std::fs::remove_file(&fresh);
        return Err(Some(why));
    }
    access::start(&exe, &format!("{AFTER_FLAG} {}", std::process::id())).map_err(|e| Some(format!("it's in place, but didn't start: {e}")))
}

/// `Drawer.exe --install-update <folder>`, as administrator, by the copy in Program Files. The
/// download is copied to where only administrators can change it, and checked there: whatever
/// the folder has now, nothing runs that isn't signed. The new version then installs itself.
fn install_update(args: &[String]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if !is_installed_copy(&exe) {
        return Err("only the copy in Program Files updates itself this way".into());
    }
    let dir = value(args, UPDATE_FLAG).ok_or("no download was named")?;
    let fresh = exe.with_file_name("Drawer.update.exe");
    crate::updates::copy_checked(Path::new(&dir), &fresh)?;
    let mut command = std::process::Command::new(&fresh);
    command.arg(SET_UP_FLAG);
    if let Some(report) = value(args, REPORT_FLAG) {
        command.args([REPORT_FLAG, &report]);
    }
    let status = command.status();
    let _ = std::fs::remove_file(&fresh);
    match status {
        Ok(s) if s.success() => Ok(()),
        // The new version has said why in the report.
        Ok(_) => Err(String::new()),
        Err(e) => Err(format!("the new version didn't start: {e}")),
    }
}

/// The argument after `flag`.
fn value(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
}

// ---- uninstalling ----

/// Runs the flag Setup, Windows or another copy of Drawer gave, if it's one of these. The exit
/// code: 0 when it worked.
pub fn run(args: &[String]) -> Option<i32> {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    Some(if has(SET_UP_FLAG) {
        reported(args, install())
    } else if has(UPDATE_FLAG) {
        reported(args, install_update(args))
    } else if has(REMOVE_FLAG) {
        reported(args, remove_installed(args))
    } else if has(QUIT_FLAG) {
        if quit_running() { 0 } else { 1 }
    } else if has(FORGET_FLAG) {
        forget(has("--data"));
        0
    } else if has(UNINSTALL_FLAG) {
        uninstall(has("--quiet"))
    } else {
        return None;
    })
}

fn quit_running() -> bool {
    drawer_win::instance::quit_primary(sandbox::window_class(), sandbox::mutex(), QUIT_WAIT)
}

/// Uninstalls the copy in Program Files: asks, has an administrator's copy remove it, then
/// takes back what's this person's.
fn uninstall(quiet: bool) -> i32 {
    use windows::Win32::UI::WindowsAndMessaging::{IDOK, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_OKCANCEL, MB_YESNO};
    if !std::env::current_exe().is_ok_and(|exe| is_installed_copy(&exe)) {
        if !quiet {
            crate::migrate::message_box("This copy of Drawer isn't installed. To remove it, quit it and delete the file.");
        }
        return 1;
    }
    if !quiet && crate::migrate::ask("Remove Drawer from this PC?\n\nWindows asks for an administrator's approval.", MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
        return 1;
    }
    let data = !quiet && crate::migrate::ask(DELETE_DATA, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES;
    match as_administrator(&format!("{REMOVE_FLAG} {AFTER_FLAG} {}", std::process::id())) {
        Ok(()) => {
            forget(data);
            0
        }
        Err(why) => {
            if let Some(why) = why.filter(|_| !quiet) {
                crate::migrate::message_box(&format!("Drawer couldn't be removed: {why}."));
            }
            1
        }
    }
}

const DELETE_DATA: &str = "Also delete your settings, snippets and clipboard history?\n\nChoose No to keep them, in case you install Drawer again. Your screenshots and recordings stay either way.";

/// The administrator's part: quits Drawer, then removes the certificate, the entries and, once
/// both this process and the one that asked have ended, the files.
fn remove_installed(args: &[String]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if !is_installed_copy(&exe) {
        return Err("this copy isn't the one in Program Files".into());
    }
    if !quit_running() {
        return Err("Drawer is still running. Quit it from its tray icon first".into());
    }
    if sandbox::dir().is_none() {
        powershell(&forget_certificate_script())?;
    }
    if let Some(lnk) = start_menu_shortcut() {
        let _ = std::fs::remove_file(lnk);
    }
    let (hive, entry) = installed_apps_entry();
    registry::delete_leaf_key(hive, &entry).map_err(|e| format!("couldn't take it off the list of installed apps: {e}"))?;
    let dir = exe.parent().ok_or("no folder")?;
    let waits: Vec<u32> = [Some(std::process::id()), after_pid(args)].into_iter().flatten().collect();
    powershell_command(&delete_files_script(dir, &waits)).ok_or("Windows didn't say where its system folder is")?.spawn().map(|_| ()).map_err(|e| format!("couldn't run PowerShell: {e}"))
}

/// Takes back what Drawer changed for this person: "Open at login", `cropmark://` links,
/// Win+V and Win+S. With `data`, its settings, snippets and clipboard history are deleted too.
fn forget(data: bool) {
    let software = sandbox::software();
    let Ok(exe) = std::env::current_exe() else { return };
    let _ = crate::migrate::set_sign_in(software, &exe, false);
    // Links, if they open this copy. The innermost key first.
    let class = format!(r"{software}\Classes\cropmark");
    let command = registry::read_string(&format!(r"{class}\shell\open\command"), None).unwrap_or_default();
    if command.to_ascii_lowercase().contains(&exe.display().to_string().to_ascii_lowercase()) {
        for key in [r"\shell\open\command", r"\shell\open", r"\shell", r"\DefaultIcon", ""] {
            let _ = registry::delete_leaf_key(Hive::User, &format!("{class}{key}"));
        }
    }
    if sandbox::dir().is_none() && clipmark::settings::Settings::load(&clipmark::settings::Settings::path(false)).win_v {
        // Windows' own history opens with it again from the next sign-in.
        let _ = drawer_win::winkeys::set_released_in(drawer_win::winkeys::EXPLORER_ADVANCED, 'V', false);
    }
    if sandbox::dir().is_none() && crate::settings::DrawerSettings::load(&crate::settings::DrawerSettings::path(false)).win_s {
        let _ = drawer_win::winkeys::set_released_in(drawer_win::winkeys::EXPLORER_ADVANCED, 'S', false);
    }
    if let Some(waiting) = crate::updates::waiting_dir() {
        clear_download(&waiting);
        let _ = waiting.parent().map(std::fs::remove_dir);
    }
    if data {
        for folder in data_folders(sandbox::roaming(), sandbox::local()) {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// Whether nothing of Drawer's, or of the apps before it, was ever kept for this person: a new
/// install, not an update. Ask before the tools open, since they make their folders.
pub fn is_new_here() -> bool {
    none_exist(&data_folders(sandbox::roaming(), sandbox::local()))
}

/// False when Windows didn't say where the folders are.
fn none_exist(folders: &[PathBuf]) -> bool {
    !folders.is_empty() && folders.iter().all(|f| !f.exists())
}

/// The folders Drawer and its tools keep settings, snippets and the clipboard history in: these
/// by name, and nothing when Windows didn't say where they are.
fn data_folders(roaming: Option<PathBuf>, local: Option<PathBuf>) -> Vec<PathBuf> {
    let roaming = roaming.filter(|p| p.is_absolute()).into_iter().flat_map(|p| ["Drawer", "Cropmark", "Clipmark", "Typemark", "Screenmark"].map(|n| p.join(n)));
    let local = local.filter(|p| p.is_absolute()).map(|p| p.join("Clipmark"));
    roaming.chain(local).collect()
}

// ---- the copy that installs (administrator) ----

/// Writes why something couldn't be done to the `--report` file (unless it's been said there
/// already). The exit code is 0 when it worked.
fn reported(args: &[String], result: Result<(), String>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(why) => {
            eprintln!("{why}");
            if let Some(report) = value(args, REPORT_FLAG).filter(|_| !why.is_empty()) {
                let _ = std::fs::write(report, &why);
            }
            1
        }
    }
}

fn install() -> Result<(), String> {
    let source = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = install_dir().ok_or("Windows didn't say where Program Files is")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    remove_set_aside(&dir);
    let target = dir.join("Drawer.exe");
    let fresh = dir.join("Drawer.new.exe");
    std::fs::copy(&source, &fresh).map_err(|e| format!("couldn't copy Drawer to {}: {e}", dir.display()))?;
    let result = prepare(&fresh).and_then(|()| put_in_place(&fresh, &target));
    if result.is_err() {
        let _ = std::fs::remove_file(&fresh);
    }
    result?;
    if let Some(lnk) = start_menu_shortcut() {
        powershell(&shortcut_script(&lnk, &target)).map_err(|e| format!("Drawer is installed, but couldn't be added to Start: {e}"))?;
    }
    list_as_installed(&target).map_err(|e| format!("Drawer is installed, but couldn't be added to the list of installed apps: {e}"))
}

/// Adds the copy in Program Files to Windows' list of installed apps, so it can be uninstalled
/// from there.
fn list_as_installed(exe: &Path) -> std::io::Result<()> {
    let (hive, entry) = installed_apps_entry();
    let quoted = format!("\"{}\"", exe.display());
    let folder = exe.parent().map(|d| d.display().to_string()).unwrap_or_default();
    for (name, text) in [
        ("DisplayName", "Drawer"),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", "Drawer"),
        ("DisplayIcon", quoted.as_str()),
        ("InstallLocation", folder.as_str()),
        ("URLInfoAbout", "https://github.com/cch340/drawer"),
        ("UninstallString", &format!("{quoted} {UNINSTALL_FLAG}")),
        ("QuietUninstallString", &format!("{quoted} {UNINSTALL_FLAG} --quiet")),
    ] {
        registry::write_string_at(hive, &entry, name, text)?;
    }
    let kilobytes = std::fs::metadata(exe).map_or(0, |m| m.len() / 1024) as u32;
    for (name, number) in [("EstimatedSize", kilobytes), ("NoModify", 1), ("NoRepair", 1)] {
        registry::write_dword_at(hive, &entry, name, number)?;
    }
    Ok(())
}

fn prepare(fresh: &Path) -> Result<(), String> {
    if sandbox::dir().is_some() {
        return Ok(()); // no certificates there
    }
    let manifest = access::with_ui_access(MANIFEST, true).ok_or("the manifest has no uiAccess mark")?;
    access::set_manifest(fresh, &manifest)?;
    powershell(&sign_script(fresh))
}

/// Moves `fresh` to `target`. A `target` still running can't be deleted but can be renamed: it's
/// set aside and deleted at the next restart of Windows.
fn put_in_place(fresh: &Path, target: &Path) -> Result<(), String> {
    if target.exists() && std::fs::remove_file(target).is_err() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let aside = target.with_file_name(format!("Drawer.old-{stamp}.exe"));
        std::fs::rename(target, &aside).map_err(|e| format!("couldn't replace {}: {e}", target.display()))?;
        delete_at_restart(&aside);
    }
    std::fs::rename(fresh, target).map_err(|e| format!("couldn't put Drawer in place: {e}"))
}

/// Deletes copies set aside by earlier installs (those no longer running).
fn remove_set_aside(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if (name.starts_with("drawer.old-") && name.ends_with(".exe")) || name == "drawer.new.exe" || name == "drawer.update.exe" {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn delete_at_restart(path: &Path) {
    use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
    use windows::core::HSTRING;
    unsafe {
        let _ = MoveFileExW(&HSTRING::from(path.as_os_str()), None, MOVEFILE_DELAY_UNTIL_REBOOT);
    }
}

/// `text` as a PowerShell string literal.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// Signs `exe` with a new certificate that this PC trusts (old ones removed first), then
/// deletes the certificate's private key.
fn sign_script(exe: &Path) -> String {
    format!(
        r#"$ErrorActionPreference = 'Stop'
$exe = {exe}
$subject = {subject}
foreach ($store in 'Root', 'TrustedPublisher') {{
    Get-ChildItem "Cert:\LocalMachine\$store" | Where-Object {{ $_.Subject -eq $subject }} | Remove-Item
}}
# Keys left by an install that was stopped halfway (earlier versions used CurrentUser).
foreach ($store in 'Cert:\LocalMachine\My', 'Cert:\CurrentUser\My') {{
    Get-ChildItem $store | Where-Object {{ $_.Subject -eq $subject }} | ForEach-Object {{
        Remove-Item -Path "$store\$($_.Thumbprint)" -DeleteKey -ErrorAction SilentlyContinue
    }}
}}
$cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $subject -CertStoreLocation Cert:\LocalMachine\My -KeyExportPolicy NonExportable -NotAfter (Get-Date).AddYears(30) -KeyLength 3072 -HashAlgorithm SHA256
try {{
    $public = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2 (,$cert.RawData)
    foreach ($store in 'Root', 'TrustedPublisher') {{
        $s = New-Object System.Security.Cryptography.X509Certificates.X509Store $store, 'LocalMachine'
        $s.Open('ReadWrite'); $s.Add($public); $s.Close()
    }}
    $signed = Set-AuthenticodeSignature -FilePath $exe -Certificate $cert -HashAlgorithm SHA256
    if ($signed.Status -ne 'Valid') {{ throw "Windows didn't accept the signature: $($signed.StatusMessage)" }}
}} finally {{
    Remove-Item -Path "Cert:\LocalMachine\My\$($cert.Thumbprint)" -DeleteKey
}}"#,
        exe = quoted(&exe.display().to_string()),
        subject = quoted(CERT_SUBJECT),
    )
}

/// Removes the certificate Drawer was signed with from the ones this PC trusts.
fn forget_certificate_script() -> String {
    format!(
        r#"$ErrorActionPreference = 'Stop'
foreach ($store in 'Root', 'TrustedPublisher') {{
    Get-ChildItem "Cert:\LocalMachine\$store" | Where-Object {{ $_.Subject -eq {} }} | Remove-Item
}}"#,
        quoted(CERT_SUBJECT)
    )
}

/// Deletes Drawer's own files in `dir` once the processes `waits` have ended, then `dir` if
/// nothing else is in it.
fn delete_files_script(dir: &Path, waits: &[u32]) -> String {
    let waits = waits.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
    format!(
        r#"$dir = {dir}
Wait-Process -Id {waits} -Timeout 600 -ErrorAction SilentlyContinue
foreach ($try in 1..20) {{
    $ours = @(Get-ChildItem -LiteralPath $dir -File | Where-Object {{ $_.Name -match '^Drawer(\.new|\.update|\.old-\d+)?\.exe$' }})
    if (-not $ours) {{ break }}
    $ours | Remove-Item -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 500
}}
if (-not (Get-ChildItem -LiteralPath $dir -Force)) {{ Remove-Item -LiteralPath $dir }}"#,
        dir = quoted(&dir.display().to_string()),
    )
}

fn shortcut_script(lnk: &Path, exe: &Path) -> String {
    let dir = exe.parent().map(|d| d.display().to_string()).unwrap_or_default();
    format!(
        r#"$ErrorActionPreference = 'Stop'
$link = (New-Object -ComObject WScript.Shell).CreateShortcut({lnk})
$link.TargetPath = {exe}
$link.WorkingDirectory = {dir}
$link.Description = 'Drawer: Cropmark, Clipmark, Typemark and Screenmark'
$link.Save()"#,
        lnk = quoted(&lnk.display().to_string()),
        exe = quoted(&exe.display().to_string()),
        dir = quoted(&dir),
    )
}

/// Windows' own PowerShell, by its full path: this runs as administrator, and a bare
/// `powershell.exe` would be looked for next to Drawer first (in Downloads, say).
fn powershell_exe() -> Option<PathBuf> {
    access::system_dir().map(|d| d.join(r"WindowsPowerShell\v1.0\powershell.exe"))
}

/// Runs `script` in Windows PowerShell, with no window. Its error output when it fails.
fn powershell(script: &str) -> Result<(), String> {
    let output = powershell_command(script).ok_or("Windows didn't say where its system folder is")?.output().map_err(|e| format!("couldn't run PowerShell: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stdout);
    let first = said.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("PowerShell stopped");
    Err(first.to_string())
}

/// Windows PowerShell, ready to run `script` with no window.
fn powershell_command(script: &str) -> Option<std::process::Command> {
    // Only Windows' own modules: the usual list starts with a folder in the user's Documents,
    // which any program can write to. Set before any command, since commands load modules.
    // Errors would come out as CLIXML: print just the message instead.
    let script = format!("$env:PSModulePath = \"$PSHOME\\Modules\"\ntry {{\n{script}\n}} catch {{ [Console]::Out.Write($_.Exception.Message); exit 1 }}");
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut command = std::process::Command::new(powershell_exe()?);
    command
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand"])
        .arg(crate::transfer::base64::encode(&utf16))
        .creation_flags(CREATE_NO_WINDOW);
    // Not Drawer's own folder, which couldn't be deleted then.
    if let Some(system) = access::system_dir() {
        command.current_dir(system);
    }
    Some(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_can_be_marked() {
        let marked = access::with_ui_access(MANIFEST, true).unwrap();
        assert!(marked.contains(r#"level="asInvoker" uiAccess="true""#));
    }

    #[test]
    fn after_reads_the_process_id() {
        let args: Vec<String> = ["Drawer.exe", "--after", "1234"].iter().map(|s| s.to_string()).collect();
        assert_eq!(after_pid(&args), Some(1234));
        assert_eq!(after_pid(&args[..2]), None);
    }

    #[test]
    fn paths_are_quoted_for_powershell() {
        assert_eq!(quoted(r"C:\Users\O'Neil\x"), r"'C:\Users\O''Neil\x'");
        let script = sign_script(Path::new(r"C:\Program Files\Drawer\Drawer.new.exe"));
        assert!(script.contains(r"$exe = 'C:\Program Files\Drawer\Drawer.new.exe'"));
        assert!(script.contains("-DeleteKey"));
    }

    #[test]
    fn the_signing_key_stays_with_administrators() {
        let script = sign_script(Path::new(r"C:\x.exe"));
        let made = script.lines().find(|l| l.contains("New-SelfSignedCertificate")).unwrap();
        assert!(made.contains(r"-CertStoreLocation Cert:\LocalMachine\My -KeyExportPolicy NonExportable"), "{made}");
        assert!(script.contains(r#"Remove-Item -Path "Cert:\LocalMachine\My\$($cert.Thumbprint)" -DeleteKey"#));
    }

    #[test]
    fn powershell_is_windows_own_with_its_own_modules() {
        let exe = powershell_exe().unwrap();
        assert!(exe.is_absolute() && exe.is_file(), "{}", exe.display());
        assert_eq!(powershell(r#"if ($env:PSModulePath -ne "$PSHOME\Modules") { throw $env:PSModulePath }"#), Ok(()));
        assert_eq!(powershell("if (-not (Get-Command New-SelfSignedCertificate)) { throw 'not found' }"), Ok(()));
    }

    #[test]
    fn a_new_install_has_none_of_the_folders() {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folders = data_folders(Some(dir.join("Roaming")), Some(dir.join("Local")));
        assert!(none_exist(&folders));
        std::fs::create_dir_all(dir.join("Roaming").join("Cropmark")).unwrap();
        assert!(!none_exist(&folders), "someone who had Cropmark before Drawer isn't new");
        assert!(!none_exist(&[]), "not when the folders aren't known");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn powershell_reports_the_first_error_line() {
        assert_eq!(powershell("exit 0"), Ok(()));
        let err = powershell("throw 'no luck'").unwrap_err();
        assert!(err.contains("no luck"), "{err}");
    }

    #[test]
    fn uninstalling_deletes_only_drawers_own_files() {
        let dir = std::env::temp_dir().join(format!("drawer-remove-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["Drawer.exe", "Drawer.old-17.exe", "Drawer.new.exe", "Drawer.update.exe", "notes.txt", "Drawer.exe.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        // Process ids are multiples of 4, so there's no process 3 to wait for.
        assert_eq!(powershell(&delete_files_script(&dir, &[3])), Ok(()));
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["Drawer.exe.txt", "notes.txt"], "and the folder stays when it isn't empty");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn data_is_deleted_by_name_and_never_from_nowhere() {
        let found = data_folders(Some(r"C:\Users\me\AppData\Roaming".into()), Some(r"C:\Users\me\AppData\Local".into()));
        assert_eq!(found.len(), 6);
        assert!(found.iter().all(|f| f.is_absolute() && f.components().count() == 7), "{found:?}");
        assert!(data_folders(None, None).is_empty() && data_folders(Some("".into()), Some("AppData".into())).is_empty());
        // Where each tool really keeps its things.
        let kept = [
            crate::settings::DrawerSettings::path(false),
            clipmark::settings::Settings::path(false),
            screenmark::settings::Settings::path(),
        ];
        let here = data_folders(sandbox::roaming(), sandbox::local());
        for file in kept {
            assert!(here.iter().any(|f| file.starts_with(f)), "{}", file.display());
        }
    }

    #[test]
    fn setup_has_the_same_id() {
        let iss = include_str!("../../installer/drawer.iss");
        assert!(iss.contains(&format!("#define Id \"{{{SETUP_ID}\"")), "Inno Setup doubles the first brace");
        assert!(iss.contains("#define Id \"DrawerSandbox\""));
    }

    #[test]
    fn the_installed_copy_is_recognized_in_any_case() {
        let exe = installed_exe().unwrap();
        assert!(is_installed_copy(&PathBuf::from(exe.display().to_string().to_uppercase())));
        assert!(!is_installed_copy(Path::new(r"C:\Users\me\Downloads\Drawer.exe")));
    }

    #[test]
    fn set_aside_copies_are_removed_and_others_kept() {
        let dir = std::env::temp_dir().join(format!("drawer-install-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["Drawer.exe", "Drawer.old-17.exe", "Drawer.new.exe", "notes.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        remove_set_aside(&dir);
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["Drawer.exe", "notes.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
