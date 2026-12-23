//! Finding and fetching a new version of Drawer. Every release has a small list attached,
//! `windows-update.json`: the newest version, where its zip is and what `Drawer.exe` in it must be
//! (its size and SHA-256), signed with the key that signs the Mac's updates. Nothing that isn't
//! signed with that key, or isn't newer than this copy, is accepted. `install::update` puts the
//! new exe in place.
//!
//! Only a release looks for updates (`release.ps1` builds with `DRAWER_UPDATES=1`): a copy built
//! from source would be replaced by an older one. See `docs/modules/updates.md`.

use crate::events::ShellEvent;
use crate::sandbox;
use crate::transfer::base64;
use drawer_shell::Proxy;
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The public half of the update key: `SUPublicEDKey` in the Mac app's Info.plist.
const KEY: &str = "IFpX4LZ610My2EyVkxhD2f++cIEwHAtC2IT9rQC3wDI=";
const LIST: &str = "https://github.com/cch340/drawer/releases/latest/download/windows-update.json";
/// Where a download may come from.
const DOWNLOADS: &str = "https://github.com/cch340/drawer/releases/download/";
/// Signed in front of the list, so nothing else signed with the key can pass for one.
const SIGNED_AS: &str = "drawer-windows-update\n";
const DAY: u64 = 24 * 60 * 60;

/// The files a download is kept in until it's installed.
pub const LIST_FILE: &str = "windows-update.json";
pub const EXE_FILE: &str = "Drawer.exe";

/// The list as it's published: `update` is an [`Update`], as text, because the signature is over
/// exactly those characters.
#[derive(serde::Serialize, serde::Deserialize)]
struct Signed {
    signature: String,
    update: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub version: String,
    /// The zip with `Drawer.exe` in it.
    pub url: String,
    pub bytes: u64,
    pub exe_bytes: u64,
    /// In hexadecimal.
    pub exe_sha256: String,
}

/// A newer version, with the signed list it's from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub update: Update,
    list: Vec<u8>,
}

impl Offer {
    /// The release's page, with what's new.
    pub fn page(&self) -> String {
        format!("https://github.com/cch340/drawer/releases/tag/v{}", self.update.version)
    }
}

/// Whether this copy updates itself.
pub fn configured() -> bool {
    option_env!("DRAWER_UPDATES").is_some() || sandbox::dir().is_some()
}

pub fn this_version() -> String {
    sandbox::value("VERSION").unwrap_or_else(|| env!("CARGO_PKG_VERSION").into())
}

fn key() -> String {
    sandbox::value("KEY").unwrap_or_else(|| KEY.into())
}

/// `1.2.0` as numbers that can be compared. Exactly three.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = version.split('.').map(|p| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok())?).collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// The update in a list, if the list is signed with `key`.
fn open_list(list: &[u8], key: &str) -> Result<Update, String> {
    let unsigned = || "it isn't signed by Drawer's maker".to_string();
    let signed: Signed = serde_json::from_slice(list).map_err(|_| "the list of versions can't be read".to_string())?;
    let key: [u8; 32] = base64::decode(key).and_then(|k| k.try_into().ok()).ok_or_else(unsigned)?;
    let signature: [u8; 64] = base64::decode(&signed.signature).and_then(|s| s.try_into().ok()).ok_or_else(unsigned)?;
    let message = [SIGNED_AS.as_bytes(), signed.update.as_bytes()].concat();
    VerifyingKey::from_bytes(&key).and_then(|k| k.verify_strict(&message, &Signature::from_bytes(&signature))).map_err(|_| unsigned())?;
    let update: Update = serde_json::from_str(&signed.update).map_err(|_| "the list of versions can't be read".to_string())?;
    let from = sandbox::value("DOWNLOADS").unwrap_or_else(|| DOWNLOADS.into());
    if numbers(&update.version).is_none() || !update.url.starts_with(&from) || update.exe_sha256.len() != 64 {
        return Err("the list of versions can't be read".into());
    }
    Ok(update)
}

/// The update in a signed list if it's newer than `current`; `None` if it isn't.
fn newer(list: &[u8], key: &str, current: &str) -> Result<Option<Update>, String> {
    let update = open_list(list, key)?;
    Ok((numbers(&update.version) > numbers(current)).then_some(update))
}

/// Asks GitHub for the newest version. Blocks.
pub fn check() -> Result<Option<Offer>, String> {
    let mut list = Vec::new();
    let url = sandbox::value("LIST").unwrap_or_else(|| LIST.into());
    drawer_win::http::get(&url, 64 * 1024, &mut list, |_, _| {})?;
    Ok(newer(&list, &key(), &this_version())?.map(|update| Offer { update, list }))
}

/// Where a download waits to be installed: `%LOCALAPPDATA%\Drawer\update`.
pub fn waiting_dir() -> Option<PathBuf> {
    sandbox::local().map(|p| p.join(r"Drawer\update"))
}

/// Downloads an update and takes its exe out, checked. The folder it's in, with the signed list
/// beside it. `progress`: from 0 to 1. Blocks.
pub fn download(offer: &Offer, mut progress: impl FnMut(f32)) -> Result<PathBuf, String> {
    let update = &offer.update;
    let mut zip = Vec::new();
    let mut said = 0;
    drawer_win::http::get(&update.url, update.bytes, &mut zip, |done, _| {
        let percent = done * 100 / update.bytes.max(1);
        if percent != said {
            said = percent;
            progress(percent as f32 / 100.0);
        }
    })?;
    let exe = unzip(&zip, update)?;
    let dir = waiting_dir().ok_or("Windows didn't say where to keep it")?;
    let kept = |e: std::io::Error| format!("couldn't keep the download: {e}");
    std::fs::create_dir_all(&dir).map_err(kept)?;
    std::fs::write(dir.join(EXE_FILE), exe).map_err(kept)?;
    std::fs::write(dir.join(LIST_FILE), &offer.list).map_err(kept)?;
    Ok(dir)
}

/// `Drawer.exe` from the zip, if it's the one the list says.
fn unzip(zip: &[u8], update: &Update) -> Result<Vec<u8>, String> {
    let broken = |_| "the download is damaged".to_string();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(broken)?;
    let file = zip.by_name(EXE_FILE).map_err(broken)?;
    let mut exe = Vec::new();
    // No more than it should be, whatever the zip says.
    file.take(update.exe_bytes + 1).read_to_end(&mut exe).map_err(|_| "the download is damaged".to_string())?;
    is_it(&exe, update)?;
    Ok(exe)
}

fn is_it(exe: &[u8], update: &Update) -> Result<(), String> {
    let hash: String = Sha256::digest(exe).iter().map(|b| format!("{b:02x}")).collect();
    let same = exe.len() as u64 == update.exe_bytes && hash.eq_ignore_ascii_case(&update.exe_sha256);
    same.then_some(()).ok_or_else(|| "the download isn't the one Drawer's maker signed".into())
}

/// Copies a downloaded exe from `dir` to `to`, and checks the copy against the signed list there:
/// what's in `dir` may have been changed since. A copy that fails is deleted.
pub fn copy_checked(dir: &Path, to: &Path) -> Result<Update, String> {
    copy_checked_with(dir, to, &key(), &this_version())
}

fn copy_checked_with(dir: &Path, to: &Path, key: &str, current: &str) -> Result<Update, String> {
    let list = std::fs::read(dir.join(LIST_FILE)).map_err(|e| format!("the download is gone: {e}"))?;
    let update = newer(&list, key, current)?.ok_or("it isn't newer than this Drawer")?;
    std::fs::copy(dir.join(EXE_FILE), to).map_err(|e| format!("couldn't copy the new version to {}: {e}", to.display()))?;
    let checked = std::fs::read(to).map_err(|e| e.to_string()).and_then(|exe| is_it(&exe, &update));
    if let Err(why) = checked {
        let _ = std::fs::remove_file(to);
        return Err(why);
    }
    Ok(update)
}

/// What Settings and the menu show about updates.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Idle,
    Checking,
    Newest,
    Downloading(f32),
    Installing,
    Failed(String),
}

#[derive(Default)]
pub struct Updates {
    /// Whether this copy updates itself.
    pub on: bool,
    /// Windows asks for an administrator to install one: the copy is in Program Files.
    pub asks: bool,
    pub state: State,
    pub available: Option<Offer>,
}

impl Updates {
    pub fn new() -> Updates {
        let asks = std::env::current_exe().is_ok_and(|exe| crate::install::is_installed_copy(&exe));
        Updates { on: configured(), asks, ..Default::default() }
    }

    pub fn busy(&self) -> bool {
        matches!(self.state, State::Checking | State::Downloading(_) | State::Installing)
    }

    /// Starts looking for a new version, on a thread of its own.
    pub fn check(&mut self, daily: bool, proxy: Proxy<ShellEvent>) {
        if !self.on || self.busy() {
            return;
        }
        self.state = State::Checking;
        std::thread::spawn(move || {
            let _ = proxy.send_event(ShellEvent::UpdateChecked { daily, result: Box::new(check()) });
        });
    }

    /// What the look brought. The version to tell the person about, once, after a daily one.
    pub fn checked(&mut self, daily: bool, result: Result<Option<Offer>, String>) -> Option<String> {
        self.state = match &result {
            Ok(None) => State::Newest,
            Ok(Some(_)) => State::Idle,
            // Nobody asked: it tries again tomorrow.
            Err(_) if daily => State::Idle,
            Err(why) => State::Failed(format!("Couldn't look for a new version: {why}.")),
        };
        let before = self.available.as_ref().map(|o| o.update.version.clone());
        if let Ok(offer) = result {
            self.available = offer;
        }
        let now = self.available.as_ref().map(|o| o.update.version.clone());
        now.filter(|v| daily && before.as_ref() != Some(v))
    }

    /// Downloads and installs the version that's available, on a thread of its own.
    pub fn install(&mut self, proxy: Proxy<ShellEvent>) {
        let Some(offer) = self.available.clone().filter(|_| !self.busy()) else { return };
        self.state = State::Downloading(0.0);
        std::thread::spawn(move || {
            let result = download(&offer, |p| {
                let _ = proxy.send_event(ShellEvent::UpdateProgress(p));
            });
            let result = result.map_err(Some).and_then(|dir| {
                let _ = proxy.send_event(ShellEvent::UpdateProgress(1.0));
                crate::install::update(&dir)
            });
            let _ = proxy.send_event(ShellEvent::UpdateInstalled(result));
        });
    }

    pub fn progress(&mut self, p: f32) {
        self.state = if p < 1.0 { State::Downloading(p) } else { State::Installing };
    }

    /// It wasn't installed: `None` when the person said no to Windows.
    pub fn failed(&mut self, why: Option<String>) {
        self.state = why.map_or(State::Idle, |w| State::Failed(format!("Couldn't update: {w}.")));
    }

    /// The harness: as if this version were there.
    pub fn pretend(state: State, version: Option<&str>) -> Updates {
        let update = |v: &str| Update { version: v.into(), url: String::new(), bytes: 0, exe_bytes: 0, exe_sha256: String::new() };
        Updates { on: true, asks: true, state, available: version.map(|v| Offer { update: update(v), list: Vec::new() }) }
    }
}

/// Whether the daily look is due, `last` seconds since 1970 having been the one before.
pub fn is_due(last: u64, now: u64) -> bool {
    now < last || now - last >= DAY
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use std::io::Write;

    fn keys(seed: u8) -> (SigningKey, String) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let public = base64::encode(key.verifying_key().as_bytes());
        (key, public)
    }

    fn list(update: &Update, key: &SigningKey) -> Vec<u8> {
        let update = serde_json::to_string(update).unwrap();
        let signature = base64::encode(&key.sign(format!("{SIGNED_AS}{update}").as_bytes()).to_bytes());
        serde_json::to_vec(&Signed { signature, update }).unwrap()
    }

    fn update_to(version: &str, exe: &[u8]) -> Update {
        let exe_sha256 = Sha256::digest(exe).iter().map(|b| format!("{b:02x}")).collect();
        Update { version: version.into(), url: format!("{DOWNLOADS}v{version}/Drawer-Windows-{version}.zip"), bytes: 100, exe_bytes: exe.len() as u64, exe_sha256 }
    }

    fn zipped(name: &str, exe: &[u8]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(exe).unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn it_trusts_the_same_key_as_the_mac() {
        let plist = include_str!("../../../macos/Resources/Info.plist");
        let after = plist.split_once("<key>SUPublicEDKey</key>").unwrap().1;
        let mac = after.split_once("<string>").unwrap().1.split_once("</string>").unwrap().0;
        assert_eq!(mac, KEY);
        assert_eq!(base64::decode(KEY).unwrap().len(), 32);
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(numbers("1.10.0") > numbers("1.9.9") && numbers("2.0.0") > numbers("1.99.99"));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "1.2.+3", "v1.2.3", "1..3", "99999999999.0.0"] {
            assert_eq!(numbers(bad), None, "{bad}");
        }
        assert!(numbers(env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    fn only_a_newer_version_signed_with_the_key_is_offered() {
        let (key, public) = keys(1);
        let update = update_to("1.3.0", b"new");
        let good = list(&update, &key);
        assert_eq!(newer(&good, &public, "1.2.0"), Ok(Some(update.clone())));
        assert_eq!(newer(&good, &public, "1.3.0"), Ok(None));
        assert_eq!(newer(&good, &public, "1.4.0"), Ok(None), "never back to an older one");

        let unsigned = Err("it isn't signed by Drawer's maker".to_string());
        assert_eq!(newer(&good, &keys(2).1, "1.2.0"), unsigned, "another key");
        let changed = String::from_utf8(good).unwrap().replace("1.3.0", "1.4.0");
        assert_eq!(newer(changed.as_bytes(), &public, "1.2.0"), unsigned, "changed after signing");
        // Signed with the key, but as something else (the Mac's list, say).
        let text = serde_json::to_string(&update).unwrap();
        let other = Signed { signature: base64::encode(&key.sign(text.as_bytes()).to_bytes()), update: text };
        assert_eq!(newer(&serde_json::to_vec(&other).unwrap(), &public, "1.2.0"), unsigned);
        assert!(newer(b"<html>", &public, "1.2.0").is_err());

        let elsewhere = Update { url: "https://example.com/Drawer.zip".into(), ..update };
        assert!(newer(&list(&elsewhere, &key), &public, "1.2.0").is_err(), "from elsewhere");
    }

    #[test]
    fn the_exe_must_be_the_one_in_the_list() {
        let update = update_to("1.3.0", b"the new one");
        assert_eq!(unzip(&zipped("Drawer.exe", b"the new one"), &update), Ok(b"the new one".to_vec()));
        assert!(unzip(&zipped("Drawer.exe", b"another one"), &update).is_err());
        assert!(unzip(&zipped("Drawer.exe", &[0; 5000]), &update).is_err(), "bigger than it says");
        assert!(unzip(&zipped("Other.exe", b"the new one"), &update).is_err());
        assert!(unzip(b"not a zip", &update).is_err());
    }

    #[test]
    fn what_changed_after_the_download_is_not_installed() {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (key, public) = keys(1);
        let to = dir.join("Drawer.update.exe");
        std::fs::write(dir.join(LIST_FILE), list(&update_to("1.3.0", b"new"), &key)).unwrap();
        std::fs::write(dir.join(EXE_FILE), b"new").unwrap();
        assert_eq!(copy_checked_with(&dir, &to, &public, "1.2.0").unwrap().version, "1.3.0");
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
        assert!(copy_checked_with(&dir, &to, &public, "1.3.0").is_err(), "not newer");
        std::fs::write(dir.join(EXE_FILE), b"bad").unwrap();
        assert!(copy_checked_with(&dir, &to, &public, "1.2.0").is_err());
        assert!(!to.exists(), "the bad copy is gone");
    }

    #[test]
    fn a_daily_look_says_so_once_and_keeps_quiet_about_trouble() {
        let offer = |v: &str| Offer { update: update_to(v, b""), list: Vec::new() };
        let mut u = Updates { on: true, ..Default::default() };
        assert_eq!(u.checked(true, Err("no connection".into())), None);
        assert_eq!(u.state, State::Idle);
        assert_eq!(u.checked(true, Ok(Some(offer("1.3.0")))).as_deref(), Some("1.3.0"));
        assert_eq!(u.checked(true, Ok(Some(offer("1.3.0")))), None, "said already");
        assert_eq!(u.checked(true, Ok(Some(offer("1.4.0")))).as_deref(), Some("1.4.0"));
        assert_eq!(u.checked(false, Err("no connection".into())), None);
        assert!(matches!(&u.state, State::Failed(why) if why.contains("no connection")));
        assert!(u.available.is_some(), "trouble later doesn't take it away");
        assert_eq!(u.checked(false, Ok(None)), None);
        assert_eq!((u.state, u.available), (State::Newest, None));
    }

    #[test]
    fn once_a_day() {
        assert!(is_due(0, now()) && is_due(1000, 1000 + DAY));
        assert!(!is_due(1000, 1000 + DAY - 1));
        assert!(is_due(1000, 500), "the clock was put back");
    }
}
