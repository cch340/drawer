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
//! 4. adds Drawer to the Start menu.
//!
//! The Drawer that asked then starts the installed copy (`--after` its process id, so the new
//! one waits for it to quit) and quits. The installed copy moves "Open at login" to itself and
//! deletes the old copy in `%LOCALAPPDATA%\Programs\Drawer`.

use drawer_win::access;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

pub const SET_UP_FLAG: &str = "--set-up-access";
pub const AFTER_FLAG: &str = "--after";
const REPORT_FLAG: &str = "--report";
const MANIFEST: &str = include_str!("../assets/drawer.manifest");
/// The subject of the signing certificate; older ones with it are removed at each install.
const CERT_SUBJECT: &str = "CN=Drawer (signed on this PC)";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `C:\Program Files\Drawer`.
pub fn install_dir() -> Option<PathBuf> {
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
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\Drawer.lnk"))
}

/// The copy `build.ps1` and earlier versions installed: `%LOCALAPPDATA%\Programs\Drawer`.
fn old_install_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join(r"Programs\Drawer"))
}

/// The process id after `--after`, if given.
pub fn after_pid(args: &[String]) -> Option<u32> {
    args.iter().position(|a| a == AFTER_FLAG).and_then(|i| args.get(i + 1)).and_then(|p| p.parse().ok())
}

// ---- the copy that asks (not administrator) ----

/// Runs the install as administrator and waits for it. `Err(None)`: the person said no.
/// Blocks: call it on a worker thread.
pub fn set_up_as_administrator() -> Result<(), Option<String>> {
    let exe = std::env::current_exe().map_err(|e| Some(e.to_string()))?;
    let report = std::env::temp_dir().join(format!("drawer-set-up-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&report);
    let code = access::run_as_administrator(&exe, &format!("{SET_UP_FLAG} {REPORT_FLAG} \"{}\"", report.display()))?;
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

/// At the start of the installed copy: "Open at login" starts this copy, and the old one in
/// `%LOCALAPPDATA%` is gone.
pub fn settle_in(exe: &Path) {
    use drawer_win::registry::{self, SOFTWARE};
    if registry::run_value_exists_in(SOFTWARE, crate::migrate::RUN_VALUE) {
        let _ = registry::set_run_value_in(SOFTWARE, crate::migrate::RUN_VALUE, exe, true);
    }
    if let Some(old) = old_install_dir() {
        let old_exe = old.join("Drawer.exe");
        if old_exe.exists() && std::fs::remove_file(&old_exe).is_ok() {
            let _ = std::fs::remove_dir(&old);
        }
    }
}

// ---- the copy that installs (administrator) ----

/// `Drawer.exe --set-up-access [--report file]`: installs, and writes why it couldn't to the
/// report file. The exit code is 0 when it worked.
pub fn set_up(args: &[String]) -> i32 {
    let report = args.iter().position(|a| a == REPORT_FLAG).and_then(|i| args.get(i + 1)).map(PathBuf::from);
    match install() {
        Ok(()) => 0,
        Err(why) => {
            eprintln!("{why}");
            if let Some(report) = report {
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
    Ok(())
}

fn prepare(fresh: &Path) -> Result<(), String> {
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
        if (name.starts_with("drawer.old-") && name.ends_with(".exe")) || name == "drawer.new.exe" {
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
    // Only Windows' own modules: the usual list starts with a folder in the user's Documents,
    // which any program can write to. Set before any command, since commands load modules.
    // Errors would come out as CLIXML: print just the message instead.
    let script = format!("$env:PSModulePath = \"$PSHOME\\Modules\"\ntry {{\n{script}\n}} catch {{ [Console]::Out.Write($_.Exception.Message); exit 1 }}");
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let exe = powershell_exe().ok_or("Windows didn't say where its system folder is")?;
    let output = std::process::Command::new(exe)
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand"])
        .arg(crate::transfer::base64::encode(&utf16))
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("couldn't run PowerShell: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stdout);
    let first = said.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("PowerShell stopped");
    Err(first.to_string())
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
    fn powershell_reports_the_first_error_line() {
        assert_eq!(powershell("exit 0"), Ok(()));
        let err = powershell("throw 'no luck'").unwrap_err();
        assert!(err.contains("no luck"), "{err}");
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
