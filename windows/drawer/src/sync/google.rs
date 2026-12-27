//! Signing in to Google in the browser, and Drawer's hidden folder in Google Drive. Everything
//! here blocks: `runner` calls it on threads of its own.
//!
//! The browser comes back to a port on this PC (Google's way for desktop apps), with a code that
//! only this Drawer can use (PKCE). Drawer asks for its own folder and nothing else.
//!
//! **Never call Google's `revoke` for one device:** it signs out all of the person's devices.

use super::doc::{CloudFile, Unreadable};
use crate::transfer::base64;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";
/// How long the browser is waited for.
const PATIENCE: Duration = Duration::from_secs(15 * 60);
/// Much more than anyone's snippets.
const LARGEST: usize = 32 * 1024 * 1024;

/// Why something didn't work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Google wants the person to sign in again.
    SignIn,
    /// Another device has a newer Drawer, whose file this one can't read.
    Newer,
    /// The person cancelled.
    Cancelled,
    /// What happened, to finish "Couldn't …: ".
    Other(String),
}

impl From<String> for Trouble {
    fn from(why: String) -> Trouble {
        Trouble::Other(why)
    }
}

/// Google's addresses, and Drawer's registration there. Not `Debug`: the key mustn't be logged.
#[derive(Clone)]
pub struct Service {
    pub sign_in: String,
    pub token: String,
    pub api: String,
    pub id: String,
    pub secret: String,
}

impl Service {
    /// `None`: this copy was built without the registration.
    pub fn google() -> Option<Service> {
        let client: Value = serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/google-client.json"))).ok()?;
        let text = |name: &str| client["installed"][name].as_str().map(String::from);
        Some(Service {
            sign_in: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            api: "https://www.googleapis.com".into(),
            id: text("client_id")?,
            secret: text("client_secret")?,
        })
    }
}

/// `text` for a web address.
pub fn escape(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    text.bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn unescape(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'+' => b' ',
            b'%' => (char::from(bytes.next()?).to_digit(16)? * 16 + char::from(bytes.next()?).to_digit(16)?) as u8,
            b => b,
        });
    }
    String::from_utf8(out).ok()
}

fn query(fields: &[(&str, &str)]) -> String {
    fields.iter().map(|(k, v)| format!("{k}={}", escape(v))).collect::<Vec<_>>().join("&")
}

/// Random text for a web address.
fn random() -> Result<String, String> {
    Ok(for_address(&drawer_win::crypto::random(32)?))
}

fn for_address(bytes: &[u8]) -> String {
    base64::encode(bytes).replace('+', "-").replace('/', "_").replace('=', "")
}

/// A sign-in that waits for the browser.
pub struct SignIn {
    service: Arc<Service>,
    listener: TcpListener,
    /// To open in the browser.
    pub address: String,
    back_to: String,
    state: String,
    verifier: String,
}

impl SignIn {
    pub fn new(service: Arc<Service>) -> Result<SignIn, String> {
        let port = |e: std::io::Error| format!("the browser couldn't come back to Drawer: {e}");
        let listener = TcpListener::bind("127.0.0.1:0").map_err(port)?;
        listener.set_nonblocking(true).map_err(port)?;
        let back_to = format!("http://{}", listener.local_addr().map_err(port)?);
        let (state, verifier) = (random()?, random()?);
        let address = format!(
            "{}?{}",
            service.sign_in,
            query(&[
                ("client_id", &service.id),
                ("redirect_uri", &back_to),
                ("response_type", "code"),
                ("scope", SCOPE),
                ("state", &state),
                ("code_challenge", &for_address(&Sha256::digest(&verifier))),
                ("code_challenge_method", "S256"),
                ("access_type", "offline"),
                ("prompt", "consent"),
            ])
        );
        Ok(SignIn { service, listener, address, back_to, state, verifier })
    }

    /// Waits until the person has chosen Allow, or `cancel` is set.
    pub fn wait(self, cancel: &AtomicBool) -> Result<Session, Trouble> {
        let until = Instant::now() + PATIENCE;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Trouble::Cancelled);
            }
            if Instant::now() > until {
                return Err(Trouble::Other("nobody signed in for 15 minutes".into()));
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if let Some(result) = self.answer(stream) {
                        return result;
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    /// Handles one visit. `None`: it wasn't Google's answer (browsers also ask for an icon).
    fn answer(&self, mut stream: TcpStream) -> Option<Result<Session, Trouble>> {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let (mut request, mut buffer) = (Vec::new(), [0; 4096]);
        while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < 64 * 1024 {
            match stream.read(&mut buffer) {
                Ok(n) if n > 0 => request.extend_from_slice(&buffer[..n]),
                _ => break,
            }
        }
        let request = String::from_utf8_lossy(&request);
        let target = request.strip_prefix("GET ").and_then(|r| r.split(' ').next()).unwrap_or_default();
        let fields: BTreeMap<String, String> =
            target.split_once('?').map_or("", |(_, q)| q).split('&').filter_map(|f| f.split_once('=')).filter_map(|(k, v)| Some((k.to_string(), unescape(v)?))).collect();
        if fields.get("state") != Some(&self.state) {
            page(&mut stream, "404 Not Found", "Nothing here", "This page is only for signing in to Drawer.");
            return None;
        }
        let result = match (fields.get("code"), fields.get("error").map(String::as_str)) {
            (Some(code), _) => self.exchange(code),
            (None, Some("access_denied") | None) => Err(Trouble::Cancelled),
            (None, Some(error)) => Err(Trouble::Other(format!("Google said “{error}”"))),
        };
        match &result {
            Ok(_) => page(&mut stream, "200 OK", "Drawer is connected", "You can close this tab and go back to Drawer."),
            Err(Trouble::Cancelled) => page(&mut stream, "200 OK", "Drawer isn't connected", "Nothing was changed. You can close this tab."),
            Err(_) => page(&mut stream, "200 OK", "Drawer isn't connected", "Go back to Drawer to see why, and try again."),
        }
        Some(result)
    }

    fn exchange(&self, code: &str) -> Result<Session, Trouble> {
        let s = &self.service;
        let fields = [
            ("client_id", s.id.as_str()),
            ("client_secret", &s.secret),
            ("code", code),
            ("code_verifier", &self.verifier),
            ("grant_type", "authorization_code"),
            ("redirect_uri", &self.back_to),
        ];
        let answer = ask_for_token(s, &fields)?;
        // Google lets people leave a box unticked.
        if !answer["scope"].as_str().unwrap_or_default().split(' ').any(|s| s == SCOPE) {
            return Err(Trouble::Other("Google Drive wasn't allowed. Try again, and tick its box if Google shows one".into()));
        }
        let text = |name: &str| answer[name].as_str().map(String::from).ok_or_else(|| Trouble::Other("Google's answer made no sense".into()));
        Ok(Session { service: self.service.clone(), refresh: text("refresh_token")?, access: Arc::new(Mutex::new(Some(text("access_token")?))) })
    }
}

fn page(stream: &mut TcpStream, status: &str, title: &str, body: &str) {
    let html = format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{title}</title><style>:root{{color-scheme:light dark}}body{{font:16px/1.5 'Segoe UI Variable','Segoe UI',system-ui,sans-serif;min-height:90vh;display:grid;place-content:center;text-align:center;margin:0 24px}}h1{{font-size:28px;font-weight:600;margin:12px 0 8px}}p{{margin:0;opacity:.75}}</style></head><body><div><svg width=\"64\" height=\"64\" viewBox=\"0 0 64 64\" aria-hidden=\"true\"><rect width=\"64\" height=\"64\" rx=\"14\" fill=\"#2b2b3a\"/><rect x=\"9\" y=\"10\" width=\"46\" height=\"18\" rx=\"3\" fill=\"#fff\"/><rect x=\"12\" y=\"34\" width=\"40\" height=\"17\" rx=\"3\" fill=\"#fff\"/><rect x=\"24\" y=\"17\" width=\"16\" height=\"4\" rx=\"2\" fill=\"#e3208b\"/><rect x=\"24\" y=\"40\" width=\"16\" height=\"4\" rx=\"2\" fill=\"#0098da\"/></svg></div><h1>{title}</h1><p>{body}</p></body></html>"
    );
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n", html.len());
    let _ = stream.write_all((head + &html).as_bytes());
}

fn ask_for_token(service: &Service, fields: &[(&str, &str)]) -> Result<Value, Trouble> {
    let answer = drawer_win::http::send("POST", &service.token, &[("Content-Type", "application/x-www-form-urlencoded")], query(fields).as_bytes(), 1 << 20)?;
    let json: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
    match (answer.status, json["error"].as_str()) {
        (200, _) => Ok(json),
        (_, Some("invalid_grant")) => Err(Trouble::SignIn),
        (status, error) => Err(Trouble::Other(format!("Google answered {status}{}", error.map_or(String::new(), |e| format!(" ({e})"))))),
    }
}

/// Signed in: `refresh` is what's kept, encrypted, between starts.
#[derive(Clone)]
pub struct Session {
    service: Arc<Service>,
    pub refresh: String,
    access: Arc<Mutex<Option<String>>>,
}

impl std::fmt::Debug for Session {
    /// Without its keys, which mustn't end up in a log.
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Session")
    }
}

/// A device's file in Drive.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Place {
    pub id: String,
    /// Google's time of its last change.
    pub modified: String,
}

/// What's in the folder.
#[derive(Clone, Debug, Default)]
pub struct Fetched {
    pub present: Vec<Place>,
    /// Those that changed since they were last read.
    pub files: Vec<(Place, CloudFile)>,
}

impl Session {
    pub fn new(service: Arc<Service>, refresh: String) -> Session {
        Session { service, refresh, access: Arc::default() }
    }

    fn renew(&self) -> Result<String, Trouble> {
        let s = &self.service;
        let fields = [("client_id", s.id.as_str()), ("client_secret", &s.secret), ("grant_type", "refresh_token"), ("refresh_token", &self.refresh)];
        let answer = ask_for_token(s, &fields)?;
        let access = answer["access_token"].as_str().ok_or_else(|| Trouble::Other("Google's answer made no sense".into()))?;
        *self.access.lock().unwrap_or_else(|e| e.into_inner()) = Some(access.into());
        Ok(access.into())
    }

    /// Asks Drive something. An answer of 404 comes back as `None`.
    fn ask(&self, method: &str, path: &str, kind: &str, body: &[u8]) -> Result<Option<Vec<u8>>, Trouble> {
        let url = format!("{}{path}", self.service.api);
        let current = self.access.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let fresh = current.is_none();
        let mut access = current.map_or_else(|| self.renew(), Ok)?;
        let send = |access: &str| drawer_win::http::send(method, &url, &[("Authorization", &format!("Bearer {access}")), ("Content-Type", kind)], body, LARGEST);
        let mut answer = send(&access)?;
        if answer.status == 401 && !fresh {
            access = self.renew()?;
            answer = send(&access)?;
        }
        match answer.status {
            200..=299 => Ok(Some(answer.body)),
            401 => Err(Trouble::SignIn),
            404 => Ok(None),
            status => {
                let json: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
                let reason = json["error"]["errors"][0]["reason"].as_str().unwrap_or_default();
                Err(match reason {
                    "insufficientPermissions" => Trouble::SignIn,
                    "storageQuotaExceeded" => Trouble::Other("your Google storage is full".into()),
                    _ => Trouble::Other(format!("Google Drive answered {status}")),
                })
            }
        }
    }

    fn ask_json(&self, path: &str) -> Result<Value, Trouble> {
        let gone = || Trouble::Other("Google Drive's answer made no sense".into());
        serde_json::from_slice(&self.ask("GET", path, "application/json", b"")?.ok_or_else(gone)?).map_err(|_| gone())
    }

    /// The Google account's address, to show.
    pub fn account(&self) -> Result<String, Trouble> {
        Ok(self.ask_json("/drive/v3/about?fields=user(emailAddress)")?["user"]["emailAddress"].as_str().unwrap_or("Google Drive").into())
    }

    fn list(&self) -> Result<Vec<Place>, Trouble> {
        let (mut places, mut more) = (Vec::new(), String::new());
        loop {
            let page = self.ask_json(&format!("/drive/v3/files?spaces=appDataFolder&pageSize=100&fields=nextPageToken,files(id,modifiedTime){more}"))?;
            for f in page["files"].as_array().into_iter().flatten() {
                if let (Some(id), Some(modified)) = (f["id"].as_str(), f["modifiedTime"].as_str()) {
                    places.push(Place { id: id.into(), modified: modified.into() });
                }
            }
            match page["nextPageToken"].as_str() {
                Some(next) if places.len() < 1000 => more = format!("&pageToken={}", escape(next)),
                _ => return Ok(places),
            }
        }
    }

    /// The files that aren't in `known`. A damaged one is left out: its device writes it again.
    pub fn fetch(&self, known: &[Place]) -> Result<Fetched, Trouble> {
        let present = self.list()?;
        let mut files = Vec::new();
        for place in present.iter().filter(|p| !known.contains(p)) {
            let Some(data) = self.ask("GET", &format!("/drive/v3/files/{}?alt=media", escape(&place.id)), "application/json", b"")? else { continue };
            match CloudFile::decode(&data) {
                Ok(file) => files.push((place.clone(), file)),
                Err(Unreadable::Newer) => return Err(Trouble::Newer),
                Err(Unreadable::Damaged) => {}
            }
        }
        Ok(Fetched { present, files })
    }

    /// Writes this device's file: over `place`, or a new one if that's gone.
    pub fn write(&self, place: Option<&Place>, file: &CloudFile) -> Result<Place, Trouble> {
        let data = file.encoded();
        let over = match place {
            Some(p) => self.ask("PATCH", &format!("/upload/drive/v3/files/{}?uploadType=media&fields=id,modifiedTime", escape(&p.id)), "application/json", &data)?,
            None => None,
        };
        let answer = match over {
            Some(answer) => answer,
            None => {
                let about = serde_json::json!({ "name": format!("{}.json", file.device.id), "parents": ["appDataFolder"] });
                let between = random()?;
                let part = "Content-Type: application/json; charset=UTF-8\r\n\r\n";
                let mut body = format!("--{between}\r\n{part}{about}\r\n--{between}\r\n{part}").into_bytes();
                body.extend_from_slice(&data);
                body.extend_from_slice(format!("\r\n--{between}--\r\n").as_bytes());
                let path = "/upload/drive/v3/files?uploadType=multipart&fields=id,modifiedTime";
                self.ask("POST", path, &format!("multipart/related; boundary={between}"), &body)?.ok_or_else(|| Trouble::Other("Google Drive answered 404".into()))?
            }
        };
        let answer: Value = serde_json::from_slice(&answer).unwrap_or_default();
        match (answer["id"].as_str(), answer["modifiedTime"].as_str()) {
            (Some(id), Some(modified)) => Ok(Place { id: id.into(), modified: modified.into() }),
            _ => Err(Trouble::Other("Google Drive's answer made no sense".into())),
        }
    }

    /// Deletes everything in Drawer's folder.
    pub fn delete_all(&self) -> Result<(), Trouble> {
        for place in self.list()? {
            self.ask("DELETE", &format!("/drive/v3/files/{}", escape(&place.id)), "application/json", b"")?;
        }
        Ok(())
    }
}
