//! Export and Import: settings, snippets and clips in one `.drawer` file, to move to another
//! PC or to a Mac. The format is the Mac app's, described in `docs/modules/transfer.md`.
//!
//! The file is JSON, or the same JSON sealed with a password: `DRAWERX1`, the PBKDF2 rounds (4
//! bytes, big-endian), the salt (16), the nonce (12), then AES-256-GCM's ciphertext and tag
//! (16). The key is PBKDF2-HMAC-SHA256 of the password (UTF-8, NFC); the first 28 bytes are
//! authenticated too. A file holding clips always has a password.
//!
//! Importing never deletes: settings are replaced, snippets and clips are added to what's
//! here. What only makes sense on another PC (shortcuts, Win+V, the save folder, app lists) is
//! in `settings.windows`; the Mac's is in `settings.mac`, which is left alone here.

use crate::host::Tools;
use crate::settings::AccentChoice;
use clipmark::model::{Kind, NewClip, now_ms};
use clipmark::settings::MAX_CLIPS_CHOICES;
use clipmark::store::{SavedClip, SavedCollection, Store};
use cropmark::app::commands::Command;
use drawer_win::crypto;
use drawer_win::shortcut::Shortcut;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::path::PathBuf;
use typemark::library::Library;

pub const EXTENSION: &str = "drawer";
const FORMAT: &str = "drawer-export";
const VERSION: u32 = 1;
const MAGIC: &[u8; 8] = b"DRAWERX1";
const HEADER_LEN: usize = 28;
const ROUNDS: u32 = 600_000;
/// The shortest password Export takes.
pub const SHORTEST_PASSWORD: usize = 8;

/// The parts of a file, as the person picks them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Parts {
    pub settings: bool,
    pub snippets: bool,
    /// Clipmark's pinned clips and collections.
    pub kept: bool,
    /// The rest of Clipmark's history.
    pub history: bool,
}

impl Parts {
    pub const ALL: Parts = Parts { settings: true, snippets: true, kept: true, history: true };

    /// What was copied may be private, so a file holding any of it always gets a password.
    pub fn needs_password(self) -> bool {
        self.kept || self.history
    }

    pub fn is_empty(self) -> bool {
        self == Parts::default()
    }

    pub fn and(self, other: Parts) -> Parts {
        Parts { settings: self.settings && other.settings, snippets: self.snippets && other.snippets, kept: self.kept && other.kept, history: self.history && other.history }
    }
}

// ---------------------------------------------------------------------------------------
// The file

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferFile {
    pub format: String,
    pub version: u32,
    /// `windows` or `mac`.
    pub platform: String,
    /// When it was made, in Unix milliseconds.
    pub exported: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<FileSettings>,
    /// The same as `snippets.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippets: Option<Library>,
    /// Clips of the history, pinned or not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clips: Option<Vec<FileClip>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collections: Option<Vec<FileCollection>>,
}

/// Choices are kept by name and checked when they're applied, so a value this version doesn't
/// know is left out rather than making the file unreadable.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub appearance: Option<String>,
    /// `system` for the system's own accent color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// Which tools are on, by name (a Mac's has `tilemark` too).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<BTreeMap<String, bool>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_capture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_sound: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_editor_after_copy: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub annotation_size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows_into_collection: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_clips: Option<usize>,
    #[serde(rename = "maxImageMB", skip_serializing_if = "Option::is_none")]
    pub max_image_mb: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_from_capture: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows_as: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fuzzy_search: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expand: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub web_search: Option<String>,
    /// What Drawer's panel finds besides apps and features.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel_files: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel_snippets: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel_clips: Option<bool>,
    /// What only makes sense on a Mac: kept as it is, never applied here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<serde_json::Value>,
    /// What only makes sense on another PC.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub windows: Option<WindowsSettings>,
}

/// Shortcuts, Win+V, the save folder and app lists: written whole, so a shortcut that's
/// missing was removed.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WindowsSettings {
    /// Every command's shortcut (none: removed).
    pub cropmark_shortcuts: BTreeMap<Command, Shortcut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clipmark_shortcut: Option<Shortcut>,
    pub win_v: bool,
    /// Missing from files made before Win+S could open the panel: left as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub win_s: Option<bool>,
    /// Missing from files made before Text actions: they're left as they are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_actions: Option<TextActions>,
    /// Missing from files made before Drawer had a panel to open: left as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_drawer: Option<OpenDrawer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub typemark_pause: Option<Shortcut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub typemark_search: Option<Shortcut>,
    /// With `~` for the user's folder.
    pub save_folder: String,
    pub ignored_apps: Vec<String>,
    pub excluded_apps: Vec<String>,
    pub suggest: bool,
    /// Screenmark's, all of them; its folder with `~` too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screenmark: Option<screenmark::settings::Settings>,
}

/// Clipmark's Text actions: whether they're on, their shortcut (none: removed), and those of
/// single actions (missing from files made before there were any: left as they are).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextActions {
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<Shortcut>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "some_known_actions")]
    pub single: Option<BTreeMap<clipmark::actions::Action, Shortcut>>,
}

fn some_known_actions<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<BTreeMap<clipmark::actions::Action, Shortcut>>, D::Error> {
    clipmark::settings::known_actions(from).map(Some)
}

/// Drawer's own shortcut, which opens its panel (none: removed).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OpenDrawer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<Shortcut>,
}

/// A clip in a file. Copied files aren't in one: they're only paths, to files the other
/// device doesn't have.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileClip {
    /// `text` or `image`.
    pub kind: String,
    #[serde(default)]
    pub text: String,
    /// PNG, like the thumbnail.
    #[serde(default, with = "base64", skip_serializing_if = "Option::is_none")]
    pub image: Option<Vec<u8>>,
    #[serde(default, with = "base64", skip_serializing_if = "Option::is_none")]
    pub thumb: Option<Vec<u8>>,
    /// Plain HTML, without the header Windows' clipboard puts before it.
    #[serde(default, with = "base64", skip_serializing_if = "Option::is_none")]
    pub html: Option<Vec<u8>>,
    #[serde(default, with = "base64", skip_serializing_if = "Option::is_none")]
    pub rtf: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub created: i64,
    pub used: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uses: Option<i64>,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileCollection {
    pub name: String,
    pub created: i64,
    #[serde(default)]
    pub rows: Vec<FileClip>,
}

/// Why a file couldn't be read or written. The messages are the Mac's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    NotDrawer,
    Newer,
    WrongPassword,
    NeedsPassword,
    CantSeal,
}

impl Failure {
    pub fn message(&self) -> &'static str {
        match self {
            Failure::NotDrawer => "This isn't a file exported from Drawer, or it's damaged.",
            Failure::Newer => "This file is from a newer Drawer. Update Drawer here, then import it again.",
            Failure::WrongPassword => "That password doesn't open this file.",
            Failure::NeedsPassword => "This file needs its password.",
            Failure::CantSeal => "Couldn't lock the file with the password.",
        }
    }
}

impl TransferFile {
    pub fn new(exported: i64) -> TransferFile {
        TransferFile { format: FORMAT.into(), version: VERSION, platform: "windows".into(), exported, settings: None, snippets: None, clips: None, collections: None }
    }

    pub fn clip_count(&self, pinned: bool) -> usize {
        self.clips.as_ref().map_or(0, |c| c.iter().filter(|c| c.pinned == pinned).count())
    }

    /// What's in it.
    pub fn parts(&self) -> Parts {
        Parts {
            settings: self.settings.is_some(),
            snippets: self.snippets.as_ref().is_some_and(|l| l.all().next().is_some()),
            kept: self.clip_count(true) > 0 || self.collections.as_ref().is_some_and(|c| !c.is_empty()),
            history: self.clip_count(false) > 0,
        }
    }

    pub fn from_mac(&self) -> bool {
        self.platform != "windows"
    }

    /// The file's bytes: JSON, sealed when there's a password.
    pub fn encoded(&self, password: Option<&str>) -> Result<Vec<u8>, Failure> {
        let json = serde_json::to_vec(self).map_err(|_| Failure::CantSeal)?;
        match password.filter(|p| !p.is_empty()) {
            Some(password) => seal(&json, password),
            None => Ok(json),
        }
    }

    pub fn decode(data: &[u8], password: Option<&str>) -> Result<TransferFile, Failure> {
        let opened;
        let json = if is_sealed(data) {
            let password = password.ok_or(Failure::NeedsPassword)?;
            opened = open(data, password)?;
            &opened[..]
        } else {
            data
        };
        #[derive(serde::Deserialize)]
        struct Header {
            format: String,
            version: u32,
        }
        let header: Header = serde_json::from_slice(json).map_err(|_| Failure::NotDrawer)?;
        if header.format != FORMAT {
            return Err(Failure::NotDrawer);
        }
        if header.version > VERSION {
            return Err(Failure::Newer);
        }
        serde_json::from_slice(json).map_err(|_| Failure::NotDrawer)
    }
}

pub fn is_sealed(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}

fn key(password: &str, salt: &[u8], rounds: u32) -> Result<[u8; 32], Failure> {
    crypto::pbkdf2_sha256(crypto::nfc(password).as_bytes(), salt, rounds).map_err(|_| Failure::CantSeal)
}

fn seal(json: &[u8], password: &str) -> Result<Vec<u8>, Failure> {
    let salt = crypto::random(16).map_err(|_| Failure::CantSeal)?;
    let nonce: [u8; crypto::NONCE_LEN] = crypto::random(crypto::NONCE_LEN).map_err(|_| Failure::CantSeal)?.try_into().map_err(|_| Failure::CantSeal)?;
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&ROUNDS.to_be_bytes());
    out.extend_from_slice(&salt);
    let key = key(password, &salt, ROUNDS)?;
    let sealed = crypto::aes_gcm_seal(&key, &nonce, &out, json).map_err(|_| Failure::CantSeal)?;
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

fn open(data: &[u8], password: &str) -> Result<Vec<u8>, Failure> {
    if data.len() <= HEADER_LEN + crypto::NONCE_LEN + crypto::TAG_LEN {
        return Err(Failure::NotDrawer);
    }
    let header = &data[..HEADER_LEN];
    let rounds = u32::from_be_bytes(header[8..12].try_into().expect("4 bytes"));
    // A made-up number of rounds could otherwise keep the PC busy for hours.
    if !(1..=10_000_000).contains(&rounds) {
        return Err(Failure::NotDrawer);
    }
    let key = key(password, &header[12..28], rounds).map_err(|_| Failure::NotDrawer)?;
    let nonce: [u8; crypto::NONCE_LEN] = data[HEADER_LEN..HEADER_LEN + crypto::NONCE_LEN].try_into().expect("nonce");
    crypto::aes_gcm_open(&key, &nonce, header, &data[HEADER_LEN + crypto::NONCE_LEN..]).map_err(|e| match e {
        crypto::OpenError::Mismatch => Failure::WrongPassword,
        crypto::OpenError::Failed(_) => Failure::NotDrawer,
    })
}

/// Bytes as base64 in JSON, as Swift's `JSONEncoder` writes `Data`.
pub(crate) mod base64 {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    pub fn decode(text: &str) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(text.len() / 4 * 3);
        let (mut acc, mut bits) = (0u32, 0);
        for c in text.bytes().filter(|c| !c.is_ascii_whitespace()) {
            if c == b'=' {
                break;
            }
            let v = ALPHABET.iter().position(|a| *a == c)? as u32;
            acc = acc << 6 | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
                acc &= (1 << bits) - 1;
            }
        }
        Some(out)
    }

    pub fn serialize<S: serde::Serializer>(bytes: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        match bytes {
            Some(b) => s.serialize_str(&encode(b)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        let text: Option<String> = serde::Deserialize::deserialize(d)?;
        text.map(|t| decode(&t).ok_or_else(|| serde::de::Error::custom("not base64"))).transpose()
    }
}

// ---------------------------------------------------------------------------------------
// Formatting: Windows' clipboard puts a header before HTML; the file has plain HTML.

/// `html` without the `Version:0.9 … StartHTML:…` header, if it has one.
pub fn plain_html(html: &[u8]) -> Vec<u8> {
    if !html.starts_with(b"Version:") {
        return html.to_vec();
    }
    let head = String::from_utf8_lossy(&html[..html.len().min(400)]);
    let field = |name: &str| -> Option<usize> {
        let at = head.find(&format!("{name}:"))? + name.len() + 1;
        head[at..].lines().next()?.trim().parse::<i64>().ok().filter(|v| *v >= 0).map(|v| v as usize)
    };
    let start = field("StartHTML").filter(|s| *s <= html.len()).or_else(|| html.iter().position(|b| *b == b'<')).unwrap_or(html.len());
    let end = field("EndHTML").filter(|e| *e >= start && *e <= html.len()).unwrap_or(html.len());
    html[start..end].to_vec()
}

/// Plain HTML in the clipboard's "HTML Format": the header giving where the document and the
/// fragment (the body's content) start and end.
pub fn clipboard_html(html: &[u8]) -> Vec<u8> {
    if html.starts_with(b"Version:") {
        return html.to_vec();
    }
    let text = String::from_utf8_lossy(html).into_owned();
    const START: &str = "<!--StartFragment-->";
    const END: &str = "<!--EndFragment-->";
    let doc = if text.contains(START) && text.contains(END) {
        text
    } else {
        let lower = text.to_ascii_lowercase();
        match (lower.find("<body").and_then(|b| lower[b..].find('>').map(|e| b + e + 1)), lower.rfind("</body>")) {
            (Some(open), Some(close)) if open <= close => format!("{}{START}{}{END}{}", &text[..open], &text[open..close], &text[close..]),
            _ => format!("<html><body>{START}{text}{END}</body></html>"),
        }
    };
    let header_len = "Version:0.9\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:0000000000\r\nEndFragment:0000000000\r\n".len();
    let start_fragment = header_len + doc.find(START).expect("marked") + START.len();
    let end_fragment = header_len + doc.find(END).expect("marked");
    let end_html = header_len + doc.len();
    format!("Version:0.9\r\nStartHTML:{header_len:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start_fragment:010}\r\nEndFragment:{end_fragment:010}\r\n{doc}").into_bytes()
}

// ---------------------------------------------------------------------------------------
// Exporting

/// What this Drawer has, in a file.
pub fn gather(parts: Parts, tools: &Tools) -> TransferFile {
    let mut file = TransferFile::new(now_ms());
    if parts.settings {
        file.settings = Some(settings(tools));
    }
    if parts.snippets {
        file.snippets = Some(tools.typemark.library().clone());
    }
    let (clips, collections) = clips_from(tools.clipmark.store(), parts);
    file.clips = clips;
    file.collections = collections;
    file
}

/// The history's clips for `parts`, without copied files: the pinned ones and collections
/// for `kept`, the rest for `history`.
pub fn clips_from(store: &Store, parts: Parts) -> (Option<Vec<FileClip>>, Option<Vec<FileCollection>>) {
    if !parts.needs_password() {
        return (None, None);
    }
    let all: Vec<_> = store.list(usize::MAX).into_iter().filter(|c| c.kind != Kind::Files).collect();
    let clips = all.iter().filter(|c| c.collection.is_none() && if c.pinned { parts.kept } else { parts.history }).map(|c| file_clip(c, store)).collect();
    let collections = parts.kept.then(|| {
        store
            .collections()
            .into_iter()
            .map(|c| FileCollection { name: c.name, created: c.created, rows: all.iter().filter(|r| r.collection == Some(c.id)).map(|r| file_clip(r, store)).collect() })
            .collect()
    });
    (Some(clips), collections)
}

fn file_clip(clip: &clipmark::model::Clip, store: &Store) -> FileClip {
    let image = clip.kind == Kind::Image;
    let (html, rtf) = if clip.formatted { store.formatting(clip.id) } else { (None, None) };
    FileClip {
        kind: if image { "image" } else { "text" }.into(),
        text: clip.text.clone(),
        image: if image { store.image_png(clip.id) } else { None },
        thumb: if image { store.thumb_png(clip.id) } else { None },
        html: html.map(|h| plain_html(&h)),
        rtf,
        width: image.then_some(clip.width as i64),
        height: image.then_some(clip.height as i64),
        source: Some(clip.source.clone()),
        created: clip.created,
        used: clip.used,
        uses: Some(clip.uses),
        pinned: clip.pinned,
    }
}

/// A choice's name in the file (its name in the settings files).
fn name<T: serde::Serialize>(value: &T) -> Option<String> {
    serde_json::to_value(value).ok()?.as_str().map(String::from)
}

/// The choice named `name`, if this version knows it.
fn named<T: DeserializeOwned>(name: &Option<String>) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(name.clone()?)).ok()
}

fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
}

/// `C:\Users\me\Pictures` as `~\Pictures`, so it fits another user name.
fn with_tilde(path: &std::path::Path) -> String {
    if let Some(home) = home()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() { "~".into() } else { format!("~\\{}", rest.display()) };
    }
    path.display().to_string()
}

fn without_tilde(path: &str) -> PathBuf {
    match (path.strip_prefix('~'), home()) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches(['\\', '/'])),
        _ => PathBuf::from(path),
    }
}

/// A save folder from a file, if it's on one of this PC's drives (`C:\…`, or `~`). Anything else
/// (`\\server\share`, `\\?\…`) mustn't even be looked at: just asking whether a network folder
/// exists has Windows sign in to that server, and the file may come from anyone.
fn local_folder(path: &str) -> Option<PathBuf> {
    use std::path::{Component, Prefix};
    let path = without_tilde(path);
    let on_a_drive = matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)));
    (on_a_drive && path.is_absolute()).then_some(path)
}

pub fn settings(tools: &Tools) -> FileSettings {
    let (crop, clip, typ) = (tools.cropmark.settings(), tools.clipmark.settings(), tools.typemark.settings());
    let accent = match tools.settings.accent {
        AccentChoice::Windows => Some("system".to_string()),
        other => name(&other),
    };
    FileSettings {
        appearance: name(&tools.settings.theme),
        accent,
        tools: Some([("cropmark", tools.settings.cropmark), ("clipmark", tools.settings.clipmark), ("typemark", tools.settings.typemark), ("screenmark", tools.settings.screenmark)].map(|(k, v)| (k.to_string(), v)).into()),
        after_capture: name(&crop.after_capture),
        play_sound: Some(crop.play_sound),
        close_editor_after_copy: Some(crop.close_editor_after_copy),
        default_tool: name(&crop.default_tool),
        annotation_size: name(&crop.annotation_size),
        rows_into_collection: Some(crop.rows_into_collection),
        max_clips: Some(clip.max_clips),
        max_image_mb: Some(clip.max_image_mb),
        hide_from_capture: Some(clip.hide_from_capture),
        rows_as: name(&clip.rows_as),
        fuzzy_search: Some(clip.fuzzy_search),
        expand: name(&typ.expand),
        web_search: name(&tools.settings.web_search),
        panel_files: Some(tools.settings.panel_files),
        panel_snippets: Some(tools.settings.panel_snippets),
        panel_clips: Some(tools.settings.panel_clips),
        mac: None,
        windows: Some(WindowsSettings {
            cropmark_shortcuts: Command::ALL.into_iter().filter_map(|c| crop.shortcut(c).map(|s| (c, s))).collect(),
            clipmark_shortcut: clip.shortcut,
            win_v: clip.win_v,
            win_s: Some(tools.settings.win_s),
            text_actions: Some(TextActions { on: clip.text_actions, shortcut: clip.actions_shortcut, single: Some(clip.action_shortcuts.clone()) }),
            open_drawer: Some(OpenDrawer { shortcut: tools.settings.open_shortcut }),
            typemark_pause: typ.pause_shortcut,
            typemark_search: typ.search_shortcut,
            save_folder: with_tilde(&crop.save_folder),
            ignored_apps: clip.ignored_apps.clone(),
            excluded_apps: typ.excluded_apps.clone(),
            suggest: typ.suggest,
            screenmark: Some(screenmark::settings::Settings { save_folder: with_tilde(&tools.screenmark.settings().save_folder).into(), ..tools.screenmark.settings().clone() }),
        }),
    }
}

// ---------------------------------------------------------------------------------------
// Before importing

/// A clip from the file as Clipmark keeps it here, or `None` if it can't be used here.
pub fn new_clip(saved: &FileClip) -> Option<NewClip> {
    let source = saved.source.clone().unwrap_or_default();
    match saved.kind.as_str() {
        "text" if !saved.text.is_empty() => Some(NewClip::text(saved.text.clone(), source).with_formatting(saved.html.as_deref().map(clipboard_html), saved.rtf.clone())),
        "image" => {
            let png = saved.image.clone()?;
            let size = |v: Option<i64>| v.filter(|v| (1..=100_000).contains(v)).map(|v| v as u32);
            let (width, height) = (size(saved.width)?, size(saved.height)?);
            let thumb = match &saved.thumb {
                Some(t) => Some(t.clone()),
                // No thumbnail: make one, as for a copy.
                None => image::load_from_memory(&png).ok().and_then(|img| clipmark::capture::image_clip(&img.to_rgba8(), &source).thumb_png),
            };
            Some(NewClip { kind: Kind::Image, text: saved.text.clone(), image_png: Some(png), thumb_png: thumb, width, height, source, html: None, rtf: None })
        }
        _ => None,
    }
}

/// What an import would do here, worked out before anything changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preview {
    pub new_snippets: usize,
    /// Abbreviations in the file that a snippet here already uses.
    pub taken_abbreviations: Vec<String>,
    pub new_pinned: usize,
    pub pinned_here: usize,
    pub new_collections: usize,
    pub collections_here: usize,
    pub new_history: usize,
    pub history_here: usize,
    /// Tools the file's settings switch on or off here.
    pub turns_on: Vec<&'static str>,
    pub turns_off: Vec<&'static str>,
    /// The other PC's save folder, when this one doesn't have it or it's not on a drive here.
    pub missing_folder: Option<String>,
    pub unpinned_here: usize,
}

pub fn preview(file: &TransferFile, tools: &Tools) -> Preview {
    let mut p = Preview::default();
    if let Some(library) = &file.snippets {
        let mut here = tools.typemark.library().to_import_into();
        let taken: std::collections::HashSet<String> = here.all().map(|(_, s)| s.abbreviation.to_lowercase()).collect();
        p.taken_abbreviations = library.all().map(|(_, s)| s.abbreviation.clone()).filter(|a| !a.is_empty() && taken.contains(&a.to_lowercase())).collect();
        p.new_snippets = here.merge(library).added;
    }
    count_clips(file, tools.clipmark.store(), &mut p);
    let on = [("cropmark", "Cropmark", tools.settings.cropmark), ("clipmark", "Clipmark", tools.settings.clipmark), ("typemark", "Typemark", tools.settings.typemark), ("screenmark", "Screenmark", tools.settings.screenmark)];
    if let Some(wanted) = file.settings.as_ref().and_then(|s| s.tools.as_ref()) {
        for (key, title, here) in on {
            match wanted.get(key) {
                Some(true) if !here => p.turns_on.push(title),
                Some(false) if here => p.turns_off.push(title),
                _ => {}
            }
        }
    }
    if let Some(folder) = file.settings.as_ref().and_then(|s| s.windows.as_ref()).map(|w| &w.save_folder)
        && !folder.is_empty()
        && local_folder(folder).is_none_or(|f| !f.is_dir())
    {
        p.missing_folder = Some(folder.clone());
    }
    p
}

/// The clip counts of `p`: which of the file's clips and collections are new to `store`.
pub fn count_clips(file: &TransferFile, store: &Store, p: &mut Preview) {
    for clip in file.clips.iter().flatten() {
        let here = new_clip(clip).is_none_or(|c| store.would_skip(&c));
        match (clip.pinned, here) {
            (true, false) => p.new_pinned += 1,
            (true, true) => p.pinned_here += 1,
            (false, false) => p.new_history += 1,
            (false, true) => p.history_here += 1,
        }
    }
    let here = store.collections();
    for c in file.collections.iter().flatten() {
        if here.iter().any(|h| h.name == c.name && h.created == c.created) {
            p.collections_here += 1;
        } else {
            p.new_collections += 1;
        }
    }
    p.unpinned_here = store.unpinned_count();
}

/// Something an import leaves out or changes, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub title: String,
    pub why: String,
}

fn note(title: impl Into<String>, why: impl Into<String>) -> Note {
    Note { title: title.into(), why: why.into() }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// What importing `parts` of `file` won't bring in.
pub fn left_out(file: &TransferFile, parts: Parts, p: &Preview) -> Vec<Note> {
    let mut notes = Vec::new();
    if parts.settings {
        let settings = file.settings.as_ref();
        match (settings.and_then(|s| s.windows.as_ref()), &p.missing_folder) {
            (None, _) => notes.push(note("Shortcuts, app lists and save folder", "They're different on a Mac. Yours stay as they are.")),
            (Some(_), Some(folder)) if local_folder(folder).is_none() => {
                notes.push(note("Save folder", format!("“{folder}” isn't on this PC's drives. Yours stays; you can choose it in Settings › Cropmark.")));
            }
            (Some(_), Some(folder)) => notes.push(note("Save folder", format!("This PC doesn't have “{folder}”. Yours stays."))),
            _ => {}
        }
        if settings.and_then(|s| s.windows.as_ref()).and_then(|w| w.screenmark.as_ref()).is_some_and(|r| r.microphone || r.camera || r.keys) {
            notes.push(note("Screenmark's microphone, camera and shortcuts you press", "Yours stay as they are. Switch them on here if you want them recorded."));
        }
        let tilemark = settings.and_then(|s| s.tools.as_ref()).is_some_and(|t| t.contains_key("tilemark"))
            || settings.and_then(|s| s.mac.as_ref()).is_some_and(|m| m.get("tilemarkCycles").is_some());
        if tilemark {
            notes.push(note("Tilemark", "Window layouts are for the Mac only: Windows has Snap."));
        }
        notes.push(note("Open at login and pausing", "Each device has its own."));
    }
    if parts.snippets && !p.taken_abbreviations.is_empty() {
        let n = p.taken_abbreviations.len();
        let shown = p.taken_abbreviations.iter().take(4).cloned().collect::<Vec<_>>().join("  ");
        let more = if n > 4 { format!(" and {} more", n - 4) } else { String::new() };
        notes.push(note(format!("{n} snippet{} you already have", plural(n)), format!("Yours stay: {shown}{more}")));
    }
    if parts.needs_password() {
        let here = if parts.kept { p.pinned_here } else { 0 } + if parts.history { p.history_here } else { 0 };
        if here > 0 {
            notes.push(note(format!("{here} clip{}", plural(here)), "Already here, or can't be used here."));
        }
        if parts.kept && p.collections_here > 0 {
            notes.push(note(format!("{} collection{}", p.collections_here, plural(p.collections_here)), "Already here."));
        }
        notes.push(note("Copied files", "Clipmark keeps only where they are on the other device, so they're never exported."));
        let most = *MAX_CLIPS_CHOICES.last().expect("choices");
        if parts.history && p.unpinned_here + p.new_history > most {
            notes.push(note("The oldest clips", format!("Clipmark keeps up to {most} unpinned clips, so older ones are deleted, including any here.")));
        }
    }
    notes
}

// ---------------------------------------------------------------------------------------
// Importing

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub settings: bool,
    /// Added, and left out (already used, or empty).
    pub snippets: Option<(usize, usize)>,
    /// Added, and left out (already here, or unusable).
    pub clips: Option<(usize, usize)>,
}

impl Imported {
    pub fn message(&self) -> String {
        let mut said = Vec::new();
        if self.settings {
            said.push("the settings".to_string());
        }
        if let Some((added, _)) = self.snippets {
            said.push(format!("{added} snippet{}", plural(added)));
        }
        if let Some((added, _)) = self.clips {
            said.push(format!("{added} clip{}", plural(added)));
        }
        let list = match said.len() {
            0 => "nothing".to_string(),
            1 => said[0].clone(),
            n => format!("{} and {}", said[..n - 1].join(", "), said[n - 1]),
        };
        let mut text = format!("Imported {list}.");
        let left = self.snippets.map_or(0, |s| s.1) + self.clips.map_or(0, |c| c.1);
        if left > 0 {
            text.push_str(&format!(" {left} left out: already here, or empty."));
        }
        text
    }
}

/// The file's clips and collections for `parts`, as the store takes them.
pub fn to_restore(file: &TransferFile, parts: Parts) -> (Vec<Option<SavedClip>>, Vec<SavedCollection>) {
    let clips = file
        .clips
        .iter()
        .flatten()
        .filter(|c| if c.pinned { parts.kept } else { parts.history })
        .map(|c| new_clip(c).map(|clip| SavedClip { clip, created: c.created, used: c.used, uses: c.uses.unwrap_or(0), pinned: c.pinned }))
        .collect();
    let collections = if parts.kept {
        file.collections.iter().flatten().map(|c| SavedCollection { name: c.name.clone(), created: c.created, rows: c.rows.iter().map(new_clip).collect() }).collect()
    } else {
        Vec::new()
    };
    (clips, collections)
}

/// Puts `parts` of `file` in. The clips go first and all together: if they can't be kept,
/// this fails and nothing has changed.
pub fn apply(file: &TransferFile, parts: Parts, tools: &mut Tools) -> Result<Imported, String> {
    let parts = parts.and(file.parts());
    let mut result = Imported::default();
    if parts.needs_password() {
        let (clips, collections) = to_restore(file, parts);
        result.clips = Some(tools.clipmark.restore(&clips, &collections)?);
    }
    if parts.snippets
        && let Some(library) = &file.snippets
    {
        let mut merged = tools.typemark.library().to_import_into();
        let done = merged.merge(library);
        if done.added > 0 {
            *tools.typemark.library_mut() = merged;
        }
        result.snippets = Some((done.added, done.skipped));
    }
    let settings = if parts.settings { file.settings.as_ref() } else { None };
    // Before anything prunes: neither the clips that just came in nor the ones that were here
    // are deleted by a smaller limit.
    let wanted = settings.and_then(|s| s.max_clips).unwrap_or(tools.clipmark.settings().max_clips);
    let have = tools.clipmark.store().unpinned_count();
    tools.clipmark.settings_mut().max_clips = clips_to_keep(wanted, have);
    if let Some(settings) = settings {
        apply_settings(settings, tools);
        result.settings = true;
    }
    Ok(result)
}

/// The limit to use: `wanted`, as one of Settings' choices, or the first that keeps all `have` clips.
pub fn clips_to_keep(wanted: usize, have: usize) -> usize {
    MAX_CLIPS_CHOICES.into_iter().find(|c| *c >= wanted.max(have)).unwrap_or(*MAX_CLIPS_CHOICES.last().expect("choices"))
}

fn set<T: PartialEq>(slot: &mut T, value: Option<T>) {
    if let Some(value) = value
        && *slot != value
    {
        *slot = value;
    }
}

pub(crate) fn apply_settings(s: &FileSettings, tools: &mut Tools) {
    set(&mut tools.settings.theme, named(&s.appearance));
    let accent = if s.accent.as_deref() == Some("system") { Some(AccentChoice::Windows) } else { named(&s.accent).filter(|a| *a != AccentChoice::Windows) };
    set(&mut tools.settings.accent, accent);
    {
        let crop = tools.cropmark.settings_mut();
        set(&mut crop.after_capture, named(&s.after_capture));
        set(&mut crop.play_sound, s.play_sound);
        set(&mut crop.close_editor_after_copy, s.close_editor_after_copy);
        set(&mut crop.default_tool, named(&s.default_tool).filter(|t| cropmark::annotations::model::Tool::STARTING.contains(t)));
        set(&mut crop.annotation_size, named(&s.annotation_size));
        set(&mut crop.rows_into_collection, s.rows_into_collection);
    }
    {
        let clip = tools.clipmark.settings_mut();
        set(&mut clip.max_image_mb, s.max_image_mb.filter(|mb| (1..=1000).contains(mb)));
        set(&mut clip.hide_from_capture, s.hide_from_capture);
        set(&mut clip.rows_as, named(&s.rows_as));
        set(&mut clip.fuzzy_search, s.fuzzy_search);
    }
    set(&mut tools.typemark.settings_mut().expand, named(&s.expand));
    set(&mut tools.settings.web_search, named(&s.web_search));
    set(&mut tools.settings.panel_files, s.panel_files);
    set(&mut tools.settings.panel_snippets, s.panel_snippets);
    set(&mut tools.settings.panel_clips, s.panel_clips);
    if let Some(w) = &s.windows {
        let crop = tools.cropmark.settings_mut();
        let shortcuts: BTreeMap<Command, Shortcut> = w.cropmark_shortcuts.clone();
        set(&mut crop.shortcuts, Some(Some(shortcuts)));
        // Only if this PC has it: otherwise the folder here stays.
        set(&mut crop.save_folder, local_folder(&w.save_folder).filter(|f| f.is_dir()));
        let clip = tools.clipmark.settings_mut();
        set(&mut clip.shortcut, Some(w.clipmark_shortcut));
        if let Some(actions) = &w.text_actions {
            set(&mut clip.text_actions, Some(actions.on));
            set(&mut clip.actions_shortcut, Some(actions.shortcut));
            set(&mut clip.action_shortcuts, actions.single.clone());
        }
        set(&mut clip.ignored_apps, Some(w.ignored_apps.clone()));
        set(&mut tools.settings.open_shortcut, w.open_drawer.as_ref().map(|o| o.shortcut));
        let typ = tools.typemark.settings_mut();
        set(&mut typ.pause_shortcut, Some(w.typemark_pause));
        set(&mut typ.search_shortcut, Some(w.typemark_search));
        set(&mut typ.excluded_apps, Some(w.excluded_apps.clone()));
        set(&mut typ.suggest, Some(w.suggest));
        if let Some(rec) = &w.screenmark {
            let folder = local_folder(&rec.save_folder.to_string_lossy()).filter(|f| f.is_dir());
            let here = tools.screenmark.settings_mut();
            let save_folder = folder.unwrap_or_else(|| here.save_folder.clone());
            // The microphone, the camera and showing shortcuts are switched on here, by the person,
            // never by a file. `left_out` says so.
            let (microphone, camera, keys) = (here.microphone, here.camera, here.keys);
            *here = screenmark::settings::Settings { save_folder, microphone, camera, keys, ..rec.clone() }.tidied();
        }
        if tools.clipmark.settings().win_v != w.win_v
            && let Err(e) = tools.clipmark.set_win_v(w.win_v)
        {
            eprintln!("couldn't change Win+V: {e}");
        }
        if let Some(on) = w.win_s.filter(|on| *on != tools.settings.win_s)
            && let Err(e) = tools.set_win_s(on)
        {
            eprintln!("couldn't change Win+S: {e}");
        }
        tools.shortcuts_changed();
    }
    // Last: switching a tool on starts it.
    if let Some(on) = &s.tools {
        if let Some(v) = on.get("cropmark").copied().filter(|v| *v != tools.settings.cropmark) {
            tools.set_cropmark_enabled(v);
        }
        if let Some(v) = on.get("clipmark").copied().filter(|v| *v != tools.settings.clipmark) {
            tools.set_clipmark_enabled(v);
        }
        if let Some(v) = on.get("typemark").copied().filter(|v| *v != tools.settings.typemark) {
            tools.set_typemark_enabled(v);
        }
        if let Some(v) = on.get("screenmark").copied().filter(|v| *v != tools.settings.screenmark) {
            tools.set_screenmark_enabled(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fails(result: Result<TransferFile, Failure>, with: Failure, what: &str) {
        assert_eq!(result.err(), Some(with), "{what}");
    }

    fn text_clip(text: &str, created: i64, used: i64) -> FileClip {
        FileClip { kind: "text".into(), text: text.into(), created, used, ..Default::default() }
    }

    #[test]
    fn the_file_and_its_password() {
        let mut file = TransferFile::new(5);
        file.snippets = Some(Library::starter());
        file.clips = Some(vec![text_clip("my secret", 1, 2)]);
        let plain = file.encoded(None).unwrap();
        assert!(!is_sealed(&plain), "no password: plain JSON");
        assert_eq!(TransferFile::decode(&plain, None).unwrap(), file, "plain round trip");

        let sealed = file.encoded(Some("café 密码")).unwrap();
        assert!(is_sealed(&sealed));
        let has = |needle: &[u8]| sealed.windows(needle.len()).any(|w| w == needle);
        assert!(!has(b"secret") && !has(b"drawer-export"), "nothing readable in it");
        assert_eq!(TransferFile::decode(&sealed, Some("café 密码")).unwrap().clips, file.clips, "sealed round trip");
        assert_eq!(TransferFile::decode(&sealed, Some("cafe\u{301} 密码")).unwrap().clips, file.clips, "é typed either way");
        fails(TransferFile::decode(&sealed, Some("nope")), Failure::WrongPassword, "wrong password");
        fails(TransferFile::decode(&sealed, None), Failure::NeedsPassword, "no password");
        let mut changed = sealed.clone();
        let n = changed.len();
        changed[n - 20] ^= 1;
        fails(TransferFile::decode(&changed, Some("café 密码")), Failure::WrongPassword, "a changed file");
        let mut endless = sealed.clone();
        endless[8..12].copy_from_slice(&[255; 4]);
        fails(TransferFile::decode(&endless, Some("x")), Failure::NotDrawer, "too many rounds");
        fails(TransferFile::decode(&sealed[..30], Some("x")), Failure::NotDrawer, "cut short");
        fails(TransferFile::decode(br#"{"groups":[]}"#, None), Failure::NotDrawer, "other JSON");
        fails(TransferFile::decode(br#"{"format":"drawer-export","version":2}"#, None), Failure::Newer, "a newer file");
        assert!(Parts { kept: true, ..Default::default() }.needs_password() && Parts { history: true, ..Default::default() }.needs_password());
        assert!(!Parts { settings: true, snippets: true, ..Default::default() }.needs_password());
    }

    /// A sealed file as the Mac makes it, by hand: the header, then CryptoKit's `combined`
    /// (nonce, ciphertext, tag), over JSON as Swift's encoder writes it (sorted keys, bytes in
    /// base64, a Mac's settings under `mac`).
    #[test]
    fn a_file_from_a_mac_opens() {
        let json = br#"{"clips":[{"created":1000,"height":5,"image":"AQID","kind":"image","pinned":false,"source":"Preview","text":"","thumb":"CQ==","used":3000,"uses":2,"width":4},{"created":1000,"html":"PGI+cGlubmVkPC9iPg==","kind":"text","pinned":true,"source":"Notes","text":"pinned","used":1000,"uses":0}],"collections":[{"created":7,"name":"Rows","rows":[{"created":7,"kind":"text","pinned":false,"text":"a\tb","used":7}]}],"exported":5,"format":"drawer-export","platform":"mac","settings":{"accent":"system","afterCapture":"copyAndSave","annotationSize":"extraLarge","appearance":"dark","closeEditorAfterCopy":true,"defaultTool":"arrow","expand":"immediately","fuzzySearch":true,"hideFromCapture":false,"mac":{"commands":["area"],"ignoredApps":["1Password"],"saveFolder":"~/Desktop","shortcuts":{"area":{"carbonModifiers":768,"keyCode":21}},"tilemarkCycles":true},"maxClips":250,"maxImageMB":30,"playSound":false,"rowsAs":"both","rowsIntoCollection":false,"tools":{"clipmark":true,"cropmark":true,"tilemark":true,"typemark":false}},"snippets":{"groups":[{"enabled":true,"id":1,"name":"Work","onlyIn":["Slack"],"snippets":[{"abbreviation":";hi","expand":"immediately","formatted":true,"id":2,"text":"**Hi**"}]}]},"version":1}"#;
        let password = "long enough";
        let salt = [7u8; 16];
        let nonce = [9u8; 12];
        let mut data = MAGIC.to_vec();
        data.extend_from_slice(&1000u32.to_be_bytes());
        data.extend_from_slice(&salt);
        let key = crypto::pbkdf2_sha256(password.as_bytes(), &salt, 1000).unwrap();
        let sealed = crypto::aes_gcm_seal(&key, &nonce, &data, json).unwrap();
        data.extend_from_slice(&nonce);
        data.extend_from_slice(&sealed);

        let file = TransferFile::decode(&data, Some(password)).unwrap();
        assert!(file.from_mac());
        assert_eq!(file.parts(), Parts::ALL);
        let s = file.settings.as_ref().unwrap();
        assert_eq!((s.max_image_mb, s.windows.as_ref()), (Some(30), None));
        assert_eq!(file.snippets.as_ref().unwrap().groups[0].snippets[0].abbreviation, ";hi");
        let image = new_clip(&file.clips.as_ref().unwrap()[0]).unwrap();
        assert_eq!((image.image_png.as_deref(), image.thumb_png.as_deref(), image.width), (Some(&[1u8, 2, 3][..]), Some(&[9u8][..]), 4));
        let text = new_clip(&file.clips.as_ref().unwrap()[1]).unwrap();
        let html = String::from_utf8(text.html.unwrap()).unwrap();
        assert!(html.starts_with("Version:0.9\r\n") && html.contains("<!--StartFragment--><b>pinned</b><!--EndFragment-->"), "{html}");
        let notes = left_out(&file, Parts::ALL, &Preview::default());
        let titles: Vec<&str> = notes.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, ["Shortcuts, app lists and save folder", "Tilemark", "Open at login and pausing", "Copied files"]);
    }

    #[test]
    fn html_loses_and_regains_the_clipboard_header() {
        let fragment = typemark::rich::cf_html("<b>bold</b>");
        let plain = plain_html(&fragment);
        assert_eq!(String::from_utf8_lossy(&plain), "<html><body><!--StartFragment--><b>bold</b><!--EndFragment--></body></html>");
        let again = clipboard_html(&plain);
        assert_eq!(plain_html(&again), plain, "round trip");
        let text = String::from_utf8(again).unwrap();
        let field = |n: &str| text[text.find(&format!("{n}:")).unwrap() + n.len() + 1..][..10].parse::<usize>().unwrap();
        assert_eq!(&text[field("StartFragment")..field("EndFragment")], "<b>bold</b>");
        assert!(text[field("StartHTML")..field("EndHTML")].starts_with("<html>"));
        let doc = String::from_utf8(clipboard_html(b"<html><body class=\"x\"><p>hi</p></body></html>")).unwrap();
        let field = |n: &str| doc[doc.find(&format!("{n}:")).unwrap() + n.len() + 1..][..10].parse::<usize>().unwrap();
        assert_eq!(&doc[field("StartFragment")..field("EndFragment")], "<p>hi</p>", "a Mac's whole document");
        assert_eq!(plain_html(b"<p>plain</p>"), b"<p>plain</p>", "already plain");
        assert_eq!(base64::decode(&base64::encode(b"any carnal pleas")).unwrap(), b"any carnal pleas");
        assert_eq!(base64::encode(b"ab"), "YWI=");
    }

    #[test]
    fn clips_go_across_and_twice_adds_nothing() {
        let mut from = Store::open_in_memory();
        let mut to = Store::open_in_memory();
        let png = drawer_win::png::encode_png(&image::RgbaImage::from_pixel(4, 5, image::Rgba([1, 2, 3, 255])), 1.0);
        let pin = from.add(&NewClip::text("pinned", "NOTEPAD.EXE").with_formatting(Some(typemark::rich::cf_html("<b>pinned</b>")), None)).unwrap().id();
        from.set_pinned(pin, true);
        from.add(&NewClip::text("shared", "")).unwrap();
        from.add(&NewClip { kind: Kind::Image, text: String::new(), image_png: Some(png.clone()), thumb_png: Some(vec![9]), width: 4, height: 5, source: String::new(), html: None, rtf: None }).unwrap();
        from.add(&NewClip::files(&[PathBuf::from(r"C:\a.txt")], "explorer.exe")).unwrap();
        from.add_collection("Rows", &[NewClip::text("same", ""), NewClip::text("same", ""), NewClip::text("last", "")]).unwrap();
        // Clips are put in order by the millisecond: these are later than the ones above.
        std::thread::sleep(std::time::Duration::from_millis(2));
        to.add(&NewClip::text("shared", "")).unwrap();
        to.add(&NewClip::text("mine", "")).unwrap();

        let kept = clips_from(&from, Parts { kept: true, ..Default::default() });
        assert_eq!(kept.0.as_ref().unwrap().iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["pinned"], "only pins");
        assert_eq!(kept.1.as_ref().map(|c| c.len()), Some(1), "and collections");
        assert_eq!(String::from_utf8_lossy(kept.0.as_ref().unwrap()[0].html.as_deref().unwrap()), "<html><body><!--StartFragment--><b>pinned</b><!--EndFragment--></body></html>", "plain HTML in the file");
        let rest = clips_from(&from, Parts { history: true, ..Default::default() });
        assert_eq!((rest.0.as_ref().unwrap().len(), rest.1.is_none()), (2, true), "only the rest, without files");

        let mut file = TransferFile::new(0);
        (file.clips, file.collections) = clips_from(&from, Parts::ALL);
        let file = TransferFile::decode(&file.encoded(Some("long enough")).unwrap(), Some("long enough")).unwrap();
        let mut p = Preview::default();
        count_clips(&file, &to, &mut p);
        assert_eq!((p.new_pinned, p.new_history, p.history_here, p.new_collections), (1, 1, 1, 1), "the preview: {p:?}");
        assert_eq!(to.list(100).len(), 2, "a preview changes nothing");
        let titles: Vec<String> = left_out(&file, Parts { history: true, ..Default::default() }, &p).into_iter().map(|n| n.title).collect();
        assert_eq!(titles, ["1 clip", "Copied files"]);

        let (clips, collections) = to_restore(&file, Parts::ALL);
        assert_eq!(to.restore(&clips, &collections).unwrap(), (5, 1), "added, and already here");
        let list = to.list(100);
        assert_eq!(list.iter().filter(|c| c.collection.is_none()).map(|c| c.text.as_str()).collect::<Vec<_>>(), ["pinned", "mine", "shared", ""], "the history in order");
        assert_eq!(list.iter().filter(|c| c.collection.is_some()).map(|c| c.text.as_str()).collect::<Vec<_>>(), ["same", "same", "last"], "every row, in order");
        let first = &list[0];
        assert!(first.pinned && first.source == "NOTEPAD.EXE" && first.formatted);
        assert_eq!(plain_html(&to.formatting(first.id).0.unwrap()), plain_html(&typemark::rich::cf_html("<b>pinned</b>")), "formatting");
        let image = list.iter().find(|c| c.kind == Kind::Image).unwrap();
        assert_eq!((to.image_png(image.id), image.width, image.height), (Some(png), 4, 5), "the image");
        let mut after = Preview::default();
        count_clips(&file, &to, &mut after);
        assert_eq!((after.new_pinned + after.new_history + after.new_collections, after.collections_here), (0, 1), "the preview once it's all here");
        let (clips, collections) = to_restore(&file, Parts::ALL);
        assert_eq!(to.restore(&clips, &collections).unwrap().0, 0, "importing twice adds nothing");
        assert_eq!(to.list(100).len(), list.len());

        let odd = TransferFile {
            clips: Some(vec![FileClip { kind: "image".into(), ..text_clip("", 1, 1) }, FileClip { kind: "video".into(), ..text_clip("x", 1, 1) }, text_clip("future", i64::MAX, i64::MAX)]),
            ..TransferFile::new(0)
        };
        let (clips, collections) = to_restore(&odd, Parts { history: true, ..Default::default() });
        assert_eq!(to.restore(&clips, &collections).unwrap(), (1, 2), "clips that can't be used are left out");
        assert!(to.list(100).iter().all(|c| c.used <= now_ms() && c.created <= now_ms()), "no times in the future");
        assert_eq!((clips_to_keep(100, 300), clips_to_keep(250, 3), clips_to_keep(9999, 0)), (500, 250, 5000), "a smaller limit deletes nothing");
    }

    fn tools() -> Tools {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("transfer-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&dir);
        crate::app::harness_tools(Default::default(), &dir)
    }

    #[test]
    fn only_folders_on_this_pcs_drives_are_looked_at() {
        assert_eq!(local_folder(r"D:\Shots"), Some(PathBuf::from(r"D:\Shots")));
        assert_eq!(local_folder("~"), home());
        assert_eq!(local_folder(r"~\Pictures"), home().map(|h| h.join("Pictures")));
        for path in [
            r"\\server\share", "//server/share", r"\/server\share", r"\\?\UNC\server\share", r"\\.\UNC\server\share",
            r"\\?\C:\Shots", r"\??\UNC\server\share", r"\Shots", "C:Shots", "Shots", "",
        ] {
            assert_eq!(local_folder(path), None, "{path}");
        }
        // "~" can't be used to get to one.
        assert!(local_folder(r"~\\server\share").is_none_or(|p| p.starts_with(home().unwrap())));
    }

    #[test]
    fn a_network_save_folder_is_left_out() {
        let mut here = tools();
        let mut file = gather(Parts { settings: true, ..Default::default() }, &here);
        // No such server: if it were looked at, nothing would come of it but a wait.
        let network = r"\\drawer-test.invalid\share";
        file.settings.as_mut().unwrap().windows.as_mut().unwrap().save_folder = network.into();
        let p = preview(&file, &here);
        assert_eq!(p.missing_folder.as_deref(), Some(network));
        let notes = left_out(&file, Parts { settings: true, ..Default::default() }, &p);
        assert!(notes[0].title == "Save folder" && notes[0].why.contains("isn't on this PC's drives"));
        let folder = here.cropmark.settings().save_folder.clone();
        apply(&file, Parts { settings: true, ..Default::default() }, &mut here).unwrap();
        assert_eq!(here.cropmark.settings().save_folder, folder);
    }

    #[test]
    fn settings_and_snippets_go_across() {
        let mut here = tools();
        let mut other = tools();
        other.cropmark.settings_mut().play_sound = false;
        other.cropmark.settings_mut().default_tool = cropmark::annotations::model::Tool::Step;
        other.cropmark.settings_mut().set_shortcut(Command::Area, None);
        other.clipmark.settings_mut().ignored_apps = vec!["Secret.exe".into()];
        other.clipmark.settings_mut().max_clips = 100;
        other.clipmark.settings_mut().text_actions = false;
        other.clipmark.settings_mut().actions_shortcut = None;
        let single = BTreeMap::from([(clipmark::actions::Action::Search, clipmark::settings::DEFAULT_ACTIONS_SHORTCUT)]);
        other.clipmark.settings_mut().action_shortcuts = single.clone();
        other.settings.accent = AccentChoice::Windows;
        other.settings.typemark = false;
        other.settings.open_shortcut = None;
        other.typemark.settings_mut().suggest = true;
        *other.screenmark.settings_mut() = screenmark::settings::Settings { fps: 30, microphone: true, camera: true, keys: true, countdown: 5, save_folder: r"\\server\share".into(), ..Default::default() };
        let mut file = gather(Parts { settings: true, snippets: true, ..Default::default() }, &other);
        file.settings.as_mut().unwrap().windows.as_mut().unwrap().save_folder = r"C:\no\such\folder".into();
        assert_eq!(file.settings.as_ref().unwrap().accent.as_deref(), Some("system"), "Windows' accent is the system's");
        let file = TransferFile::decode(&file.encoded(None).unwrap(), None).unwrap();

        let p = preview(&file, &here);
        assert_eq!((p.turns_off.clone(), p.missing_folder.clone()), (vec!["Typemark"], Some(r"C:\no\such\folder".to_string())));
        let notes = left_out(&file, Parts { settings: true, ..Default::default() }, &p);
        assert_eq!(notes[0].title, "Save folder");
        assert!(notes.iter().any(|n| n.title.contains("microphone")), "says that it doesn't");
        let folder = here.cropmark.settings().save_folder.clone();
        let unpinned = here.clipmark.store().unpinned_count();
        let result = apply(&file, Parts::ALL, &mut here).unwrap();
        assert!(result.settings && result.clips.is_none(), "{result:?}");
        assert!(!here.cropmark.settings().play_sound && here.cropmark.settings().default_tool == cropmark::annotations::model::Tool::Step);
        assert_eq!(here.cropmark.settings().shortcut(Command::Area), None, "a removed shortcut stays removed");
        assert_eq!(here.cropmark.settings().shortcut(Command::FullScreen), Some(Command::FullScreen.default_shortcut()));
        assert_eq!(here.clipmark.settings().ignored_apps, ["Secret.exe"], "app lists");
        assert_eq!(here.clipmark.settings().max_clips, clips_to_keep(100, unpinned), "a smaller limit deletes nothing");
        assert!(here.typemark.settings().suggest && here.settings.accent == AccentChoice::Windows && !here.settings.typemark);
        let rec = here.screenmark.settings();
        assert_eq!((rec.fps, rec.countdown), (30, 5));
        assert!(!rec.microphone && !rec.camera && !rec.keys, "a file never switches these on");
        assert_eq!(rec.save_folder, screenmark::settings::default_save_folder(), "a folder on a network is left out");
        assert_eq!(here.cropmark.settings().save_folder, folder, "a missing folder is left out");

        assert!(!here.clipmark.settings().text_actions && here.clipmark.settings().actions_shortcut.is_none());

        assert_eq!(here.clipmark.settings().action_shortcuts, single);
        assert_eq!(here.settings.open_shortcut, None);

        // From before single actions had shortcuts: they stay. One this version doesn't know is left out.
        let before: TextActions = serde_json::from_str(r#"{"on":true}"#).unwrap();
        assert_eq!(before.single, None);
        let newer: TextActions = serde_json::from_str(r#"{"on":true,"single":{"search":{"vk":84,"mods":3},"translate":{"vk":85,"mods":3}}}"#).unwrap();
        assert_eq!(newer.single, Some(single));

        // A file from before Text actions and the panel leaves them, and their shortcuts, as they are.
        let mut older = file.clone();
        older.settings.as_mut().unwrap().windows.as_mut().unwrap().text_actions = None;
        older.settings.as_mut().unwrap().windows.as_mut().unwrap().open_drawer = None;
        here.settings.open_shortcut = Some(crate::settings::DEFAULT_OPEN_SHORTCUT);
        here.clipmark.settings_mut().text_actions = true;
        here.clipmark.settings_mut().actions_shortcut = Some(clipmark::settings::DEFAULT_ACTIONS_SHORTCUT);
        apply(&older, Parts { settings: true, ..Default::default() }, &mut here).unwrap();
        assert!(here.clipmark.settings().text_actions && here.clipmark.settings().actions_shortcut.is_some());
        assert_eq!(here.settings.open_shortcut, Some(crate::settings::DEFAULT_OPEN_SHORTCUT));

        // Nor does one switch them off.
        let mut quiet = file.clone();
        *quiet.settings.as_mut().unwrap().windows.as_mut().unwrap().screenmark.as_mut().unwrap() = Default::default();
        here.screenmark.settings_mut().microphone = true;
        apply(&quiet, Parts { settings: true, ..Default::default() }, &mut here).unwrap();
        assert!(here.screenmark.settings().microphone);
        let p = preview(&quiet, &here);
        assert!(!left_out(&quiet, Parts { settings: true, ..Default::default() }, &p).iter().any(|n| n.title.contains("microphone")));

        // From a Mac: no shortcuts or app lists, names a Mac uses, values from the future.
        let mut s = file.settings.clone().unwrap();
        s.windows = None;
        s.mac = Some(serde_json::json!({"tilemarkCycles": true}));
        s.appearance = Some("from the future".into());
        s.accent = Some("teal".into());
        s.web_search = Some("duckduckgo".into());
        (s.panel_files, s.panel_snippets, s.panel_clips) = (Some(false), Some(true), None);
        s.default_tool = Some("crop".into());
        let mac = TransferFile { platform: "mac".into(), settings: Some(s), ..TransferFile::new(0) };
        let theme = here.settings.theme;
        apply(&mac, Parts::ALL, &mut here).unwrap();
        assert_eq!((here.settings.theme, here.settings.accent), (theme, AccentChoice::Teal), "unknown values are left out");
        assert_eq!(here.settings.web_search, crate::panel::web::WebSearch::DuckDuckGo);
        assert_eq!((here.settings.panel_files, here.settings.panel_snippets, here.settings.panel_clips), (false, true, false), "what a file doesn't say stays");
        // Win+S travels between PCs. (Nothing is registered or written here.)
        here.set_win_s(true).unwrap();
        let mine = serde_json::to_value(settings(&here)).unwrap();
        assert!(mine["windows"]["winS"] == true && mine["panelSnippets"] == true, "{mine}");
        assert_eq!(here.cropmark.settings().default_tool, cropmark::annotations::model::Tool::Step, "a tool that can't start the editor is left out");
        assert_eq!(here.clipmark.settings().ignored_apps, ["Secret.exe"], "a Mac's file leaves the app lists");
        assert!(left_out(&mac, Parts::default(), &Preview::default()).is_empty(), "nothing picked, nothing to say");
    }
}
