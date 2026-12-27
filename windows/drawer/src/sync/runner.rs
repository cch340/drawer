//! When a sync runs, and what Settings › Sync shows. Google is asked on threads of their own, one
//! job at a time; everything that touches the snippets and settings happens here, on the event
//! loop, so nothing changes under it.

use super::doc::{CloudFile, Device, Doc};
use super::engine::{Joining, Local, PLATFORM, Plan, State};
use super::google::{Fetched, Place, Service, Session, SignIn, Trouble};
use super::{backup, settings};
use crate::events::ShellEvent;
use crate::host::Tools;
use crate::sandbox;
use drawer_shell::Proxy;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Changes here are looked for this often at most, and only when something happens in Drawer.
const LOOK: Duration = Duration::from_secs(2);
/// A change is sent this long after the last one.
const SETTLE: Duration = Duration::from_secs(5);
const EVERY: Duration = Duration::from_secs(5 * 60);
const RETRY: Duration = Duration::from_secs(2 * 60);
/// This PC's file is written this often even without changes, so the others show when it synced.
const SAY_HELLO: u64 = 15 * 60 * 1000;

/// A button in Settings › Sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Connect…, or Sign In… when Google wants that again.
    Connect,
    OpenAgain,
    /// Stop waiting for the browser, or don't join.
    Cancel,
    /// Start Syncing.
    Join,
    Now,
    Disconnect { delete: bool },
    Snippets(bool),
    Settings(bool),
    /// Go back to the copy made then.
    Restore(u64),
}

/// What a job brought.
#[derive(Debug)]
pub enum Answer {
    SignedIn(Result<Connected, Trouble>),
    Fetched(Result<Fetched, Trouble>),
    Written(Result<Place, Trouble>),
    Deleted(Result<(), Trouble>),
}

#[derive(Clone, Debug)]
pub struct Connected {
    session: Session,
    account: String,
    fetched: Fetched,
}

/// Another device's file, as last read.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Other {
    device: Device,
    synced: u64,
    left: bool,
}

/// What's kept between starts, in `state.json`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Saved {
    state: State,
    account: String,
    /// The last sync that worked, in Unix milliseconds.
    last: u64,
    /// The files as last read, so only changed ones are read again.
    read: Vec<Place>,
    /// By file.
    others: BTreeMap<String, Other>,
    /// This PC's file, and when it was written.
    file: Option<Place>,
    written: u64,
}

#[derive(Clone, Debug, Default)]
enum Phase {
    #[default]
    Off,
    /// The browser is open.
    Waiting { address: String, cancel: Arc<AtomicBool> },
    /// Signed in, and there's something in Drive already: the person says whether to join.
    Found(Box<(Connected, Joining)>),
    On,
    /// Google wants the person to sign in again.
    SignIn,
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq)]
pub enum View {
    /// This copy was built without Drawer's registration at Google.
    CantSync,
    Off,
    Waiting,
    Found { device: String, synced: u64, joining: Joining },
    On { busy: bool },
    SignIn,
}

/// A device in "Your devices".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub here: bool,
    pub mac: bool,
    pub synced: u64,
}

#[derive(Default)]
pub struct Sync {
    /// `%APPDATA%\Drawer\Sync`. `None`: nothing is kept (the harness).
    dir: Option<PathBuf>,
    service: Option<Arc<Service>>,
    proxy: Option<Proxy<ShellEvent>>,
    session: Option<Session>,
    saved: Saved,
    phase: Phase,
    /// The last thing that failed, for the page.
    pub problem: Option<String>,
    /// The job that's running; an answer to another one is too late.
    job: u64,
    busy: bool,
    /// What's being written: it counts as unsent until it's there.
    writing: bool,
    next_look: Option<Instant>,
    next_sync: Option<Instant>,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn new_id() -> String {
    // Without random numbers there'd be two alike; Windows always has them.
    drawer_win::crypto::random(16).expect("random numbers").iter().map(|b| format!("{b:02x}")).collect()
}

fn local(tools: &Tools) -> Local {
    Local { library: tools.typemark.library().clone(), settings: settings::gather(tools) }
}

/// Everything sync may change, written now.
fn save_tools(tools: &Tools, live: bool) -> io::Result<()> {
    tools.typemark.save_now()?;
    tools.clipmark.save_now()?;
    tools.cropmark.save_now()?;
    tools.screenmark.save_now()?;
    if live { tools.settings.save(&crate::settings::DrawerSettings::path(false)) } else { Ok(()) }
}

fn write_file(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

/// Whether a JSON file is there and readable.
fn readable(path: &Path) -> bool {
    std::fs::read(path).is_ok_and(|data| serde_json::from_slice::<serde_json::Value>(&data).is_ok())
}

pub fn counted(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

impl Sync {
    /// Sync as it was when Drawer last ran. Call it before the tools read their files.
    pub fn load(proxy: Proxy<ShellEvent>) -> Sync {
        let dir = sandbox::roaming().map(|d| d.join(r"Drawer\Sync"));
        let mut sync = Sync { dir, service: Service::google().map(Arc::new), proxy: Some(proxy), ..Sync::default() };
        sync.read_kept();
        // What's in a file that's gone or damaged isn't deleted: it comes back from the others.
        if !readable(&typemark::library::Library::path(false)) {
            sync.saved.state.forget_snippets();
        }
        let files = [crate::settings::DrawerSettings::path(false), clipmark::settings::Settings::path(false), typemark::settings::Settings::path(false), screenmark::settings::Settings::path()];
        if !files.iter().all(|f| readable(f)) || !readable(&cropmark::settings::Settings::path(false)) {
            sync.saved.state.forget_settings();
        }
        sync
    }

    fn read_kept(&mut self) {
        let (Some(dir), Some(service)) = (&self.dir, &self.service) else { return };
        let Some(saved) = std::fs::read(dir.join("state.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()) else { return };
        self.saved = saved;
        let key = std::fs::read(dir.join("google.dat")).ok().and_then(|d| drawer_win::protect::unprotect(&d).ok()).and_then(|k| String::from_utf8(k).ok());
        self.session = key.map(|k| Session::new(service.clone(), k));
        self.phase = if self.session.is_some() { Phase::On } else { Phase::SignIn };
    }

    fn keep(&self) -> io::Result<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let mut saved = self.saved.clone();
        saved.state.dirty |= self.writing;
        write_file(&dir.join("state.json"), &serde_json::to_vec(&saved).map_err(io::Error::other)?)
    }

    fn keep_or_say(&mut self) {
        if let Err(e) = self.keep() {
            self.problem = Some(format!("Couldn't save what's synced: {e}."));
        }
    }

    fn copies(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join("Copies"))
    }

    /// Runs `work` on a thread of its own; its answer comes back to `answered`.
    fn start(&mut self, work: impl FnOnce() -> Answer + Send + 'static) {
        let Some(proxy) = self.proxy.clone() else { return };
        self.job += 1;
        self.busy = true;
        let job = self.job;
        std::thread::spawn(move || {
            let _ = proxy.send_event(ShellEvent::SyncAnswered(job, Box::new(work())));
        });
    }

    /// The running job's answer isn't wanted any more.
    fn drop_job(&mut self) {
        self.job += 1;
        self.busy = false;
        self.saved.state.dirty |= std::mem::take(&mut self.writing);
        if let Phase::Waiting { cancel, .. } = &self.phase {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn asked(&mut self, ask: Ask, tools: &mut Tools) {
        match ask {
            Ask::Connect => self.connect(),
            Ask::OpenAgain => self.open_browser(),
            Ask::Cancel => self.cancel(),
            Ask::Join => match std::mem::take(&mut self.phase) {
                Phase::Found(found) => self.join(found.0, tools),
                // Asked twice.
                other => self.phase = other,
            },
            Ask::Now => self.fetch(),
            Ask::Disconnect { delete } => self.disconnect(delete),
            Ask::Snippets(on) => {
                self.saved.state.sync_snippets(on);
                self.changed_choice();
            }
            Ask::Settings(on) => {
                self.saved.state.sync_settings(on);
                self.changed_choice();
            }
            Ask::Restore(at) => self.restore(at, tools),
        }
    }

    /// Stops waiting for the browser, or doesn't join. Nothing, once it syncs.
    pub fn cancel(&mut self) {
        if !matches!(self.phase, Phase::Waiting { .. } | Phase::Found(_)) {
            return;
        }
        self.drop_job();
        self.phase = if self.saved.state.device.id.is_empty() { Phase::Off } else { Phase::SignIn };
    }

    fn changed_choice(&mut self) {
        // A sync that's running started with the old choice; the files are read again after it.
        self.keep_or_say();
        self.next_sync = Some(Instant::now());
    }

    fn connect(&mut self) {
        let Some(service) = self.service.clone() else { return };
        self.drop_job();
        self.problem = None;
        let sign_in = match SignIn::new(service) {
            Ok(s) => s,
            Err(why) => return self.problem = Some(format!("Couldn't sign in: {why}.")),
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.phase = Phase::Waiting { address: sign_in.address.clone(), cancel: cancel.clone() };
        self.open_browser();
        self.start(move || {
            Answer::SignedIn(sign_in.wait(&cancel).and_then(|session| {
                let (account, fetched) = (session.account()?, session.fetch(&[])?);
                Ok(Connected { session, account, fetched })
            }))
        });
    }

    fn open_browser(&mut self) {
        let Phase::Waiting { address, .. } = &self.phase else { return };
        if !cfg!(test) && let Err(why) = drawer_win::access::start(Path::new(address), "") {
            self.problem = Some(format!("Couldn't open your browser: {why}"));
        }
    }

    pub fn answered(&mut self, job: u64, answer: Answer, tools: &mut Tools) {
        if job != self.job {
            return;
        }
        self.busy = false;
        match answer {
            Answer::SignedIn(Ok(connected)) => self.signed_in(connected, tools),
            Answer::SignedIn(Err(why)) => {
                self.phase = if self.saved.state.device.id.is_empty() { Phase::Off } else { Phase::SignIn };
                self.problem = match why {
                    Trouble::Cancelled => None,
                    Trouble::SignIn => Some("Couldn't sign in: Google didn't accept it. Try again.".into()),
                    Trouble::Newer => Some(NEWER.into()),
                    Trouble::Other(why) => Some(format!("Couldn't sign in: {why}.")),
                };
            }
            Answer::Fetched(Ok(fetched)) => self.take(fetched, tools),
            Answer::Written(Ok(place)) => {
                self.writing = false;
                // Its own file isn't read again.
                self.saved.read.retain(|p| p.id != place.id);
                self.saved.read.push(place.clone());
                self.saved.file = Some(place);
                self.saved.written = now_ms();
                self.synced();
            }
            Answer::Deleted(Ok(())) => self.forget(),
            Answer::Deleted(Err(why)) => self.failed("Couldn't delete the copy in Google Drive", why),
            Answer::Fetched(Err(why)) | Answer::Written(Err(why)) => {
                self.saved.state.dirty |= std::mem::take(&mut self.writing);
                self.failed("Couldn't sync", why);
            }
        }
    }

    fn failed(&mut self, what: &str, why: Trouble) {
        self.next_sync = Some(Instant::now() + RETRY);
        self.problem = match why {
            Trouble::SignIn => {
                self.phase = Phase::SignIn;
                None
            }
            Trouble::Newer => Some(NEWER.into()),
            Trouble::Cancelled => None,
            Trouble::Other(why) => Some(format!("{what}: {why}. Your changes are kept, and Drawer tries again in a few minutes.")),
        };
    }

    fn signed_in(&mut self, connected: Connected, tools: &mut Tools) {
        // Signed in again, to the same account: it goes on where it was.
        if !self.saved.state.device.id.is_empty() && self.saved.account == connected.account {
            return self.join(connected, tools);
        }
        // Another account than before: this PC leaves that one, whatever is chosen next.
        self.forget();
        let docs: Vec<Doc> = connected.fetched.files.iter().map(|(_, f)| f.doc.clone()).collect();
        if docs.iter().all(Doc::is_empty) {
            return self.join(connected, tools);
        }
        let joining = State::default().preview(&local(tools), &docs);
        self.phase = Phase::Found(Box::new((connected, joining)));
    }

    /// Starts syncing with this account.
    fn join(&mut self, connected: Connected, tools: &mut Tools) {
        if self.saved.state.device.id.is_empty() {
            let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into());
            self.saved.state = State::new(Device { id: new_id(), name, platform: PLATFORM.into() });
        }
        self.saved.account = connected.account;
        if let Some(dir) = &self.dir {
            let kept = drawer_win::protect::protect(connected.session.refresh.as_bytes()).map_err(io::Error::other).and_then(|key| write_file(&dir.join("google.dat"), &key));
            if let Err(e) = kept {
                self.phase = Phase::Off;
                self.problem = Some(format!("Couldn't keep the sign-in: {e}."));
                return;
            }
        }
        self.session = Some(connected.session);
        self.phase = Phase::On;
        self.problem = None;
        self.take(connected.fetched, tools);
    }

    fn fetch(&mut self) {
        let Some(session) = self.session.clone().filter(|_| !self.busy && matches!(self.phase, Phase::On)) else { return };
        let known = self.saved.read.clone();
        self.start(move || Answer::Fetched(session.fetch(&known)));
    }

    /// The other devices' files are here: does the sync, then writes this PC's.
    fn take(&mut self, fetched: Fetched, tools: &mut Tools) {
        let there = |id: &String| fetched.present.iter().any(|p| p.id == *id);
        self.saved.others.retain(|id, _| there(id));
        if self.saved.file.as_ref().is_some_and(|f| !there(&f.id)) {
            self.saved.file = None;
        }
        for (place, file) in &fetched.files {
            // This PC's own, written without the answer reaching it. It may hold changes from
            // before the state here was lost, so it's read like the others.
            if file.device.id == self.saved.state.device.id {
                self.saved.file.get_or_insert_with(|| place.clone());
            } else {
                self.saved.others.insert(place.id.clone(), Other { device: file.device.clone(), synced: file.synced, left: file.left });
            }
        }
        let docs: Vec<Doc> = fetched.files.into_iter().map(|(_, f)| f.doc).collect();
        if let Err(e) = self.apply(&docs, tools) {
            // Not read, as far as the next sync knows.
            self.next_sync = Some(Instant::now() + RETRY);
            self.problem = Some(format!("Couldn't save what came from your other devices: {e}."));
            return;
        }
        self.saved.read = fetched.present;
        let now = now_ms();
        if self.saved.state.dirty || self.saved.file.is_none() || now.saturating_sub(self.saved.written) >= SAY_HELLO {
            self.write(now, false);
        } else {
            self.synced();
        }
    }

    fn write(&mut self, now: u64, left: bool) {
        let Some(session) = self.session.clone() else { return };
        let place = self.saved.file.clone();
        let mut file = CloudFile::new(self.saved.state.device.clone(), now, self.saved.state.doc.clone());
        file.left = left;
        self.saved.state.dirty = false;
        self.writing = true;
        self.keep_or_say();
        self.start(move || Answer::Written(session.write(place.as_ref(), &file)));
    }

    fn synced(&mut self) {
        self.saved.last = now_ms();
        self.problem = None;
        let next = if self.saved.state.dirty { SETTLE } else { EVERY };
        self.next_sync = Some(Instant::now() + next);
        self.keep_or_say();
    }

    /// One sync of what's here. An error leaves the snippets and settings to be done again: see
    /// `engine` for the order.
    fn apply(&mut self, docs: &[Doc], tools: &mut Tools) -> io::Result<()> {
        let before = self.saved.state.clone();
        let here = local(tools);
        let now = now_ms();
        let plan = self.saved.state.sync(&here, docs, now, &mut new_id);
        if !plan.is_empty() {
            let copied = self.copies().map_or(Ok(()), |dir| backup::keep(&dir, &here, &self.why(&plan), now).map(|_| ()));
            if let Err(e) = copied.and_then(|()| self.keep()) {
                self.saved.state = before;
                return Err(e);
            }
            if let Some(library) = plan.library {
                *tools.typemark.library_mut() = library;
            }
            settings::apply(&plan.settings, tools);
        }
        save_tools(tools, self.dir.is_some())?;
        self.saved.state.done(&local(tools));
        self.keep()
    }

    /// What a copy is from before: "Before MacBook Air changed 2 snippets."
    fn why(&self, plan: &Plan) -> String {
        if self.saved.last == 0 {
            return "Before sync was turned on.".into();
        }
        let names: Vec<&str> = self.saved.others.values().filter(|o| plan.from.contains(&o.device.id)).map(|o| o.device.name.as_str()).collect();
        let who = if let [one] = names[..] { one } else { "your other devices" };
        let what = match (plan.snippets_changed, plan.settings.is_empty()) {
            (0, true) => "your snippet groups".into(),
            (0, false) => "your settings".into(),
            (n, true) => counted(n, "snippet"),
            (n, false) => format!("{} and your settings", counted(n, "snippet")),
        };
        format!("Before {who} changed {what}.")
    }

    fn restore(&mut self, at: u64, tools: &mut Tools) {
        let Some(dir) = self.copies() else { return };
        let Some(copy) = backup::list(&dir).into_iter().find(|c| c.at == at) else { return };
        // Changes made a moment ago keep their own time.
        self.saved.state.record(&local(tools), now_ms(), &mut new_id);
        if let Err(e) = backup::keep(&dir, &local(tools), "Before you went back to an earlier version.", now_ms()) {
            self.problem = Some(format!("Couldn't keep a copy of what's here, so nothing was restored: {e}."));
            return;
        }
        let copy = copy.local();
        *tools.typemark.library_mut() = copy.library;
        settings::apply(&copy.settings, tools);
        if let Err(e) = save_tools(tools, true) {
            self.problem = Some(format!("Couldn't save what was restored: {e}."));
        }
        self.saved.state.record(&local(tools), now_ms(), &mut new_id);
        self.keep_or_say();
        self.next_sync = Some(Instant::now());
    }

    fn disconnect(&mut self, delete: bool) {
        let session = self.session.clone();
        self.drop_job();
        match session {
            Some(session) if delete && matches!(self.phase, Phase::On) => self.start(move || Answer::Deleted(session.delete_all())),
            session => {
                // The others no longer list it. If that doesn't get through, they show when it
                // last synced.
                if let (Some(session), Some(place)) = (session, self.saved.file.clone()) {
                    let mut file = CloudFile::new(self.saved.state.device.clone(), now_ms(), self.saved.state.doc.clone());
                    file.left = true;
                    std::thread::spawn(move || _ = session.write(Some(&place), &file));
                }
                self.forget();
            }
        }
    }

    /// Signed out, on this PC only (see `google`). The snippets, settings and copies stay.
    fn forget(&mut self) {
        (self.saved, self.session, self.phase, self.problem) = Default::default();
        (self.next_look, self.next_sync) = Default::default();
        for name in ["google.dat", "state.json"] {
            if let Some(file) = self.dir.as_ref().map(|d| d.join(name))
                && let Err(e) = std::fs::remove_file(&file)
                && e.kind() != io::ErrorKind::NotFound
            {
                self.problem = Some(format!("Couldn't delete {}: {e}.", file.display()));
            }
        }
    }

    #[cfg(test)]
    fn address(&self) -> String {
        if let Phase::Waiting { address, .. } = &self.phase { address.clone() } else { panic!("not waiting: {:?}", self.phase) }
    }

    /// Called whenever something happened in Drawer. Notes changes, and starts a sync when it's
    /// time. Gives when to call it again, and whether the page changed.
    pub fn tick(&mut self, tools: &Tools, now: Instant) -> (Option<Instant>, bool) {
        if !matches!(self.phase, Phase::On | Phase::SignIn) || self.proxy.is_none() {
            return (None, false);
        }
        let mut looked = false;
        if self.next_look.is_none_or(|t| now >= t) {
            let sent = !std::mem::take(&mut self.saved.state.dirty);
            self.saved.state.record(&local(tools), now_ms(), &mut new_id);
            if self.saved.state.dirty {
                self.keep_or_say();
                self.next_sync = Some(now + SETTLE);
            }
            self.saved.state.dirty |= !sent;
            self.next_look = Some(now + LOOK);
            looked = true;
        }
        // What happened too soon after the last look is looked at then.
        let look_again = self.next_look.filter(|_| !looked);
        if !matches!(self.phase, Phase::On) {
            return (look_again, false);
        }
        let due = *self.next_sync.get_or_insert(now);
        if !self.busy && now >= due {
            self.next_sync = Some(now + EVERY);
            self.fetch();
            return (look_again, true);
        }
        let wake = if self.busy { look_again } else { Some(look_again.map_or(due, |l| l.min(due))) };
        (wake, false)
    }

    // ---- for the page ----

    pub fn view(&self) -> View {
        match &self.phase {
            Phase::Off if self.service.is_none() => View::CantSync,
            Phase::Off => View::Off,
            Phase::Waiting { .. } => View::Waiting,
            Phase::Found(found) => {
                let (connected, joining) = &**found;
                let newest = connected.fetched.files.iter().map(|(_, f)| f).max_by_key(|f| f.synced);
                View::Found { device: newest.map_or(String::new(), |f| f.device.name.clone()), synced: newest.map_or(0, |f| f.synced), joining: joining.clone() }
            }
            Phase::On => View::On { busy: self.busy },
            Phase::SignIn => View::SignIn,
        }
    }

    pub fn account(&self) -> &str {
        &self.saved.account
    }

    pub fn last(&self) -> u64 {
        self.saved.last
    }

    pub fn snippets_on(&self) -> bool {
        !self.saved.state.snippets_off
    }

    pub fn settings_on(&self) -> bool {
        !self.saved.state.settings_off
    }

    /// This PC, then the others, the one that synced last first.
    pub fn devices(&self) -> Vec<Listed> {
        let here = Listed { name: self.saved.state.device.name.clone(), here: true, mac: false, synced: self.saved.last };
        let others = self.saved.others.values().filter(|o| !o.left);
        let mut others: Vec<Listed> = others.map(|o| Listed { name: o.device.name.clone(), here: false, mac: o.device.platform == "mac", synced: o.synced }).collect();
        others.sort_by_key(|o| std::cmp::Reverse(o.synced));
        std::iter::once(here).chain(others).collect()
    }

    /// The copies there are, newest first: when, and before what.
    pub fn versions(&self) -> Vec<(u64, String)> {
        match self.copies() {
            Some(dir) => backup::list(&dir).into_iter().map(|c| (c.at, c.why)).collect(),
            None => {
                let (hour, now) = (60 * 60 * 1000, now_ms());
                let samples = [(2, "Before MacBook Air changed 2 snippets."), (26, "Before MacBook Air changed your settings."), (80, "Before sync was turned on.")];
                samples.map(|(ago, why)| (now - ago * hour, why.to_string())).into()
            }
        }
    }

    /// The harness: as if it were in this state. Nothing signs in or syncs.
    pub fn pretend(state: &str) -> Option<Sync> {
        let minute = 60 * 1000;
        let now = now_ms();
        let service = Service { sign_in: String::new(), token: String::new(), api: String::new(), id: String::new(), secret: String::new() };
        let service = Arc::new(service);
        let mac = Device { id: "mac".into(), name: "MacBook Air".into(), platform: "mac".into() };
        let saved = Saved {
            state: State::new(Device { id: "pc".into(), name: "Desk PC".into(), platform: PLATFORM.into() }),
            account: "alex@example.com".into(),
            last: now - 2 * minute,
            others: [("f".to_string(), Other { device: mac.clone(), synced: now - 10 * minute, left: false })].into(),
            ..Saved::default()
        };
        let mut sync = Sync { service: Some(service.clone()), saved, ..Sync::default() };
        sync.phase = match state {
            "off" => Phase::Off,
            "waiting" => Phase::Waiting { address: String::new(), cancel: Arc::default() },
            "found" => {
                let place = Place { id: "f".into(), modified: String::new() };
                let fetched = Fetched { present: vec![place.clone()], files: vec![(place, CloudFile::new(mac, now - 10 * minute, Doc::default()))] };
                let connected = Connected { session: Session::new(service, String::new()), account: String::new(), fetched };
                Phase::Found(Box::new((connected, Joining { synced: 24, here: 6, after: 29, replaced: vec![";addr".into()] })))
            }
            "on" | "syncing" | "failed" | "leaving" | "versions" => Phase::On,
            "again" => Phase::SignIn,
            _ => return None,
        };
        sync.busy = state == "syncing";
        sync.problem = (state == "failed").then(|| "Couldn't sync: there's no connection to the server. Your changes are kept, and Drawer tries again in a few minutes.".into());
        Some(sync)
    }
}

const NEWER: &str = "Another of your devices has a newer Drawer. Update Drawer here to keep syncing.";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, channel};

    #[derive(Default)]
    struct Drive {
        files: BTreeMap<String, (String, u32)>,
        made: u32,
        /// The PKCE challenge of the sign-in under way.
        challenge: String,
        /// Google wants the person to sign in again.
        signed_out: bool,
        /// Access keys given out; only the last works.
        keys: u32,
        broken: bool,
    }

    /// Google, as far as Drawer uses it, on this PC.
    fn pretend_google() -> (Arc<Service>, Arc<Mutex<Drive>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let drive = Arc::new(Mutex::new(Drive::default()));
        let theirs = drive.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                serve(stream.unwrap(), &mut theirs.lock().unwrap());
            }
        });
        let service = Service { sign_in: format!("{at}/auth"), token: format!("{at}/token"), api: at, id: "the id".into(), secret: "the secret".into() };
        (Arc::new(service), drive)
    }

    fn serve(mut stream: TcpStream, d: &mut Drive) {
        let (mut got, mut buffer) = (Vec::new(), [0; 65536]);
        let (head, body) = loop {
            let n = stream.read(&mut buffer).unwrap();
            if n == 0 {
                return;
            }
            got.extend_from_slice(&buffer[..n]);
            let text = String::from_utf8_lossy(&got).into_owned();
            let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
            let length = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ").and_then(|n| n.parse::<usize>().ok())).unwrap_or(0);
            if body.len() >= length {
                break (head.to_string(), body.to_string());
            }
        };
        let mut line = head.split(' ');
        let (method, path) = (line.next().unwrap(), line.next().unwrap());
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let place = |id: &str, n: u32| json!({ "id": id, "modifiedTime": format!("time {n}") });
        let id = path.rsplit('/').next().unwrap().to_string();
        let allowed = head.contains(&format!("Authorization: Bearer key {}\r\n", d.keys)) || head.ends_with(&format!("Authorization: Bearer key {}", d.keys));
        let (status, answer) = if path == "/token" {
            let fields: BTreeMap<&str, &str> = body.split('&').filter_map(|f| f.split_once('=')).collect();
            assert_eq!((fields["client_id"], fields["client_secret"]), ("the%20id", "the%20secret"));
            if let Some(verifier) = fields.get("code_verifier") {
                use sha2::Digest;
                let proof = crate::transfer::base64::encode(&sha2::Sha256::digest(verifier)).replace('+', "-").replace('/', "_").replace('=', "");
                assert_eq!((proof.as_str(), fields["code"]), (d.challenge.as_str(), "a%2Fcode"));
                d.signed_out = false;
            }
            d.keys += 1;
            match d.signed_out {
                true => (400, json!({ "error": "invalid_grant" }).to_string()),
                false => (200, json!({ "access_token": format!("key {}", d.keys), "refresh_token": "a refresh key", "scope": "https://www.googleapis.com/auth/drive.appdata" }).to_string()),
            }
        } else if d.broken {
            (503, String::new())
        } else if !allowed {
            (401, String::new())
        } else {
            match (method, path) {
                ("GET", "/drive/v3/about") => (200, json!({ "user": { "emailAddress": "alex@example.com" } }).to_string()),
                ("GET", "/drive/v3/files") => {
                    assert!(query.contains("spaces=appDataFolder"));
                    (200, json!({ "files": d.files.iter().map(|(id, (_, n))| place(id, *n)).collect::<Vec<_>>() }).to_string())
                }
                ("POST", _) => {
                    let parts: Vec<&str> = body.split("\r\n\r\n").collect();
                    let about: Value = serde_json::from_str(parts[1].split("\r\n--").next().unwrap()).unwrap();
                    assert_eq!(about["parents"], json!(["appDataFolder"]));
                    d.made += 1;
                    let id = format!("file{}", d.made);
                    d.files.insert(id.clone(), (parts[2].split("\r\n--").next().unwrap().into(), 1));
                    (200, place(&id, 1).to_string())
                }
                ("PATCH", _) if d.files.contains_key(&id) => {
                    let file = d.files.get_mut(&id).unwrap();
                    *file = (body, file.1 + 1);
                    (200, place(&id, file.1).to_string())
                }
                ("GET", _) if d.files.contains_key(&id) => (200, d.files[&id].0.clone()),
                ("DELETE", _) => (204, d.files.remove(&id).map_or(String::new(), |_| String::new())),
                _ => (404, String::new()),
            }
        };
        let _ = stream.write_all(format!("HTTP/1.1 {status} x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).as_bytes());
    }

    struct Pc {
        sync: Sync,
        tools: Tools,
        events: Receiver<ShellEvent>,
        dir: PathBuf,
    }

    impl Pc {
        fn new(name: &str, service: &Arc<Service>) -> Pc {
            let dir = std::env::temp_dir().join("drawer-tests").join(format!("sync-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let tools = crate::app::harness_tools(Default::default(), &dir);
            let (sync, events) = Pc::sync(&dir, service);
            Pc { sync, tools, events, dir }
        }

        fn sync(dir: &Path, service: &Arc<Service>) -> (Sync, Receiver<ShellEvent>) {
            let (to, events) = channel();
            let to = Mutex::new(to);
            let proxy = Proxy::from_fn(move |e| to.lock().unwrap().send(e).is_ok());
            let mut sync = Sync { dir: Some(dir.join("Sync")), service: Some(service.clone()), proxy: Some(proxy), ..Sync::default() };
            sync.read_kept();
            (sync, events)
        }

        /// Drawer quits and starts again.
        fn restart(&mut self) {
            (self.sync, self.events) = Pc::sync(&self.dir, self.sync.service.as_ref().unwrap());
        }

        /// Handles answers until nothing is running.
        fn finish(&mut self) {
            while self.sync.busy {
                let ShellEvent::SyncAnswered(job, answer) = self.events.recv_timeout(Duration::from_secs(20)).expect("an answer") else { panic!() };
                self.sync.answered(job, *answer, &mut self.tools);
            }
        }

        fn ask(&mut self, ask: Ask) {
            self.sync.asked(ask, &mut self.tools);
            self.finish();
        }

        /// The person signs in in the browser.
        fn sign_in(&mut self, drive: &Mutex<Drive>, says: &str) -> String {
            self.sync.asked(Ask::Connect, &mut self.tools);
            let address = self.sync.address();
            let field = |name: &str| address.split(['?', '&']).find_map(|f| f.strip_prefix(&format!("{name}="))).unwrap().to_string();
            assert_eq!(field("scope"), "https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive.appdata");
            drive.lock().unwrap().challenge = field("code_challenge");
            let back = field("redirect_uri").replace("%3A", ":").replace("%2F", "/");
            let visit = |path: &str| {
                let mut page = Vec::new();
                let mut stream = TcpStream::connect(back.strip_prefix("http://").unwrap()).unwrap();
                stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes()).unwrap();
                stream.read_to_end(&mut page).unwrap();
                String::from_utf8(page).unwrap()
            };
            assert!(visit("/favicon.ico").starts_with("HTTP/1.1 404"));
            assert!(visit("/?state=made-up&code=stolen").starts_with("HTTP/1.1 404"), "only an answer to this sign-in counts");
            let page = visit(&format!("/?state={}&{says}", field("state")));
            self.finish();
            page
        }

        fn add(&mut self, abbreviation: &str, text: &str) {
            let library = self.tools.typemark.library_mut();
            let id = library.add_snippet(0);
            let s = library.snippet_mut(id).unwrap();
            (s.abbreviation, s.text) = (abbreviation.into(), text.into());
        }

        fn has(&self, abbreviation: &str) -> Option<String> {
            self.tools.typemark.library().by_abbreviation(abbreviation).map(|s| s.text.clone())
        }
    }

    #[test]
    fn two_pcs_connect_sync_and_disconnect() {
        let (service, drive) = pretend_google();
        let (mut desk, mut laptop) = (Pc::new("desk", &service), Pc::new("laptop", &service));
        desk.add(";addr", "1 Synced Street");
        desk.tools.settings.theme = drawer_shell::theme::ThemeChoice::Dark;

        // Saying no changes nothing.
        assert!(desk.sign_in(&drive, "error=access_denied").contains("isn't connected"));
        assert_eq!((desk.sync.view(), desk.sync.problem.clone()), (View::Off, None));
        // The first device starts straight away.
        assert!(desk.sign_in(&drive, "code=a%2Fcode&scope=x").contains("Drawer is connected"));
        assert_eq!((desk.sync.view(), desk.sync.account(), desk.sync.problem.as_deref()), (View::On { busy: false }, "alex@example.com", None));
        assert_eq!(drive.lock().unwrap().files.len(), 1);
        let sealed = std::fs::read(desk.dir.join(r"Sync\google.dat")).unwrap();
        assert!(!sealed.windows(7).any(|w| w == b"refresh"), "the key isn't readable on disk");

        // The second one says first what will happen.
        laptop.add(";addr", "2 Laptop Lane");
        laptop.add(";mine", "only here");
        laptop.sign_in(&drive, "code=a%2Fcode");
        let View::Found { joining, .. } = laptop.sync.view() else { panic!("{:?}", laptop.sync.view()) };
        assert_eq!((joining.synced, joining.here, joining.after, joining.replaced), (6, 7, 7, vec![";addr".to_string()]));
        assert_eq!((laptop.has(";addr").unwrap().as_str(), drive.lock().unwrap().files.len()), ("2 Laptop Lane", 1), "nothing yet");
        laptop.ask(Ask::Join);
        assert_eq!((laptop.has(";addr").unwrap().as_str(), laptop.has(";mine").unwrap().as_str()), ("1 Synced Street", "only here"));
        assert_eq!(laptop.tools.settings.theme, drawer_shell::theme::ThemeChoice::Dark);
        assert_eq!(laptop.sync.versions()[0].1, "Before sync was turned on.");
        assert_eq!(laptop.sync.devices().len(), 2);

        // A change is noticed, and reaches the other after a restart.
        laptop.add(";new", "from the laptop");
        let now = Instant::now();
        let (wake, _) = laptop.sync.tick(&laptop.tools, now);
        assert!(laptop.sync.saved.state.dirty && wake == Some(now + SETTLE), "sent once it settles");
        laptop.restart();
        assert!(laptop.sync.saved.state.dirty, "still to be sent");
        laptop.sync.tick(&laptop.tools, now + SETTLE);
        laptop.finish();
        desk.ask(Ask::Now);
        assert_eq!((desk.has(";new").unwrap().as_str(), desk.has(";mine").unwrap().as_str()), ("from the laptop", "only here"));
        let copies = desk.sync.versions();
        assert!(copies[0].1.contains("changed 2 snippets."), "{copies:?}");
        let writes = |d: &Mutex<Drive>| d.lock().unwrap().files.values().map(|f| f.1).sum::<u32>();
        laptop.ask(Ask::Now);
        desk.ask(Ask::Now);
        let before = writes(&drive);
        laptop.ask(Ask::Now);
        desk.ask(Ask::Now);
        assert_eq!(writes(&drive), before, "nothing changed, nothing written");

        // Going back counts as the newest change.
        desk.ask(Ask::Restore(copies[0].0));
        desk.ask(Ask::Now);
        laptop.ask(Ask::Now);
        assert_eq!((desk.has(";new"), laptop.has(";new"), laptop.has(";addr").is_some()), (None, None, true));

        // Trouble: nothing is lost, and it goes on afterwards.
        drive.lock().unwrap().broken = true;
        desk.add(";late", "while Drive was down");
        desk.sync.tick(&desk.tools, Instant::now() + LOOK);
        desk.ask(Ask::Now);
        assert!(desk.sync.problem.as_ref().unwrap().contains("503") && desk.sync.saved.state.dirty, "{:?}", desk.sync.problem);
        {
            let mut d = drive.lock().unwrap();
            (d.broken, d.signed_out) = (false, true);
            d.keys += 1;
        }
        desk.ask(Ask::Now);
        assert_eq!(desk.sync.view(), View::SignIn);
        desk.sign_in(&drive, "code=a%2Fcode");
        assert_eq!((desk.sync.view(), desk.sync.problem.as_deref()), (View::On { busy: false }, None), "it goes on where it was");
        laptop.ask(Ask::Now);
        assert_eq!(laptop.has(";late").unwrap(), "while Drive was down");
        assert_eq!(drive.lock().unwrap().files.len(), 2);

        // Leaving keeps what's here. The others go on.
        laptop.ask(Ask::Disconnect { delete: false });
        assert_eq!((laptop.sync.view(), laptop.has(";late").is_some()), (View::Off, true));
        assert!(!laptop.dir.join(r"Sync\google.dat").exists() && !laptop.sync.versions().is_empty(), "the copies stay");
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(20));
            desk.ask(Ask::Now);
            if desk.sync.devices().len() == 1 {
                break;
            }
        }
        assert_eq!(desk.sync.devices().len(), 1, "it's no longer listed");
        desk.ask(Ask::Disconnect { delete: true });
        assert_eq!((desk.sync.view(), drive.lock().unwrap().files.len(), desk.has(";late").is_some()), (View::Off, 0, true));
        let _ = std::fs::remove_dir_all(&desk.dir);
        let _ = std::fs::remove_dir_all(&laptop.dir);
    }
}
