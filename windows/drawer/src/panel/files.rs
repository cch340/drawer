//! The files and folders Drawer's panel finds by name: first the ones opened before in any app,
//! which are read as the panel opens and are there at once, then those in Windows' search index,
//! which answers a moment after typing pauses. The rules are pure; `drawer_win::search` asks.

use super::ranking::{Match, Name, fold};
use crate::events::ShellEvent;
use drawer_shell::Proxy;
use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// How long typing has to pause before the index is asked.
pub const PAUSE: Duration = Duration::from_millis(150);
/// How many files are listed at most, and how many of those opened before.
pub const MOST: usize = 6;
const MOST_OPENED: usize = 3;

/// A file or folder the panel can open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelFile {
    pub path: String,
}

impl PanelFile {
    pub fn new(path: impl Into<String>) -> PanelFile {
        PanelFile { path: path.into() }
    }

    pub fn name(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or(&self.path)
    }

    /// The folder it's in, with `~` for the person's own.
    pub fn folder(&self, home: &str) -> String {
        let folder = self.path.rsplit_once('\\').map_or("", |(folder, _)| folder);
        match inside(folder, home) {
            Some("") => "~".into(),
            Some(rest) => format!("~\\{rest}"),
            None if folder.len() == 2 => format!("{folder}\\"),
            None => folder.into(),
        }
    }

    /// Its name among what was used.
    pub fn key(&self) -> String {
        format!("{KEY}{}", self.path)
    }
}

pub const KEY: &str = "file:";

pub fn home() -> String {
    std::env::var("USERPROFILE").unwrap_or_default()
}

/// The rest of `path` when it's in `folder` ("" when it's that folder).
fn inside<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let start = path.get(..folder.len()).filter(|s| !folder.is_empty() && s.eq_ignore_ascii_case(folder))?;
    let rest = &path[start.len()..];
    if rest.is_empty() { Some(rest) } else { rest.strip_prefix('\\') }
}

/// The index is asked from this many letters on: two find thousands. In Chinese, two are a word.
pub fn is_enough(typed: &str) -> bool {
    let letters = typed.chars().count();
    letters >= 3 || letters == 2 && !typed.is_ascii()
}

/// Where Windows and programs keep things, besides in the person's own folder.
#[derive(Clone, Debug, Default)]
pub struct Places {
    home: String,
    /// Other people's folders, Windows, and installed programs.
    others: Vec<String>,
}

impl Places {
    pub fn here() -> Places {
        let home = home();
        let users = home.rsplit_once('\\').map(|(users, _)| users.to_string());
        let others = ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData"].into_iter().filter_map(|name| std::env::var(name).ok());
        Places { others: others.chain(users).filter(|p| p.len() > 3).collect(), home }
    }

    /// Whether `path` is something programs keep for themselves: Windows' and programs' folders, the
    /// person's AppData, anything hidden by its name, and what builds leave behind. Shortcuts too:
    /// what they lead to is found itself.
    fn is_for_programs(&self, path: &str) -> bool {
        const BUILDS: [&str; 5] = ["node_modules", "build", "target", "obj", "__pycache__"];
        let is = |part: &str, name: &str| part.eq_ignore_ascii_case(name);
        let rest = match inside(path, &self.home) {
            Some(rest) => rest,
            None if self.others.iter().any(|place| inside(path, place).is_some()) => return true,
            None => path.get(3..).unwrap_or(""),
        };
        let name = path.rsplit('\\').next().unwrap_or("");
        rest.is_empty()
            || is(rest.split('\\').next().unwrap_or(""), "AppData")
            || rest.split('\\').any(|part| part.starts_with(['.', '$', '~']) || BUILDS.iter().any(|b| is(part, b)))
            || is(name, "desktop.ini")
            || is(name, "thumbs.db")
            || name.len() > 4 && name.get(name.len() - 4..).is_some_and(|end| is(end, ".lnk"))
    }
}

/// How well a file's name has what's typed (`fold`ed): it's all of it, its start, or in it.
fn how_well(name: &str, typed: &str) -> Option<u8> {
    let name = fold(name);
    let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem);
    if name == typed || stem == typed {
        Some(0)
    } else if name.starts_with(typed) {
        Some(1)
    } else {
        // The index may see words where there are none.
        typed.split_whitespace().all(|word| name.contains(word)).then_some(2)
    }
}

/// The best of what the index found (`found`: changed last first): how well the name matches, how
/// much it's opened from the panel (`used`), how lately in any app (`opened`: newest first), then
/// what was changed last.
fn best(typed: &str, found: Vec<String>, places: &Places, used: &HashMap<String, f64>, opened: &[(PanelFile, Name)]) -> Vec<PanelFile> {
    let typed = fold(typed.trim());
    let lately: HashMap<&str, usize> = opened.iter().enumerate().map(|(i, (file, _))| (file.path.as_str(), i)).collect();
    let mut all: Vec<(u8, f64, usize, usize, PanelFile)> = found
        .into_iter()
        .filter(|path| !places.is_for_programs(path))
        .enumerate()
        .filter_map(|(i, path)| {
            let file = PanelFile { path };
            let how = how_well(file.name(), &typed)?;
            Some((how, used.get(&file.key()).copied().unwrap_or(0.0), lately.get(file.path.as_str()).copied().unwrap_or(usize::MAX), i, file))
        })
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)).then((a.2, a.3).cmp(&(b.2, b.3))));
    all.into_iter().take(20).map(|one| one.4).collect()
}

/// The files opened before that `typed` finds, best first.
pub fn opened_with(typed: &str, opened: &[(PanelFile, Name)], used: impl Fn(&str) -> f64) -> Vec<PanelFile> {
    let typed = fold(typed);
    let mut found: Vec<(Match, f64, usize)> = opened.iter().enumerate().filter_map(|(i, (file, name))| Some((name.matches(&typed)?, used(&file.key()), i))).collect();
    found.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)));
    found.into_iter().take(MOST_OPENED).map(|(_, _, i)| opened[i].0.clone()).collect()
}

/// Files opened before, newest first, with the names that find them.
pub type Opened = Arc<Vec<(PanelFile, Name)>>;

struct Asked {
    typed: String,
    used: HashMap<String, f64>,
}

#[derive(Default)]
struct State {
    opened: Opened,
    reading: bool,
    /// What the index was asked last, and what it found.
    found: Option<(String, Vec<PanelFile>)>,
    is_off: bool,
}

/// By default it finds nothing (tests).
#[derive(Default)]
pub struct FileList {
    state: Arc<Mutex<State>>,
    /// Where to say there's more. Without it nothing is read.
    proxy: Option<Proxy<ShellEvent>>,
    /// The only files there are (the harness and tests).
    fixed: Option<Vec<PanelFile>>,
    asker: Option<Sender<Asked>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

fn named(files: impl IntoIterator<Item = PanelFile>) -> Opened {
    let name = |file: PanelFile| {
        let name = Name::new(&[file.name()], "");
        (file, name)
    };
    Arc::new(files.into_iter().map(name).collect())
}

impl FileList {
    pub fn new(proxy: Proxy<ShellEvent>) -> FileList {
        FileList { proxy: Some(proxy), ..Default::default() }
    }

    /// Only `files`, of which `opened` were opened before.
    pub fn only(files: Vec<PanelFile>, opened: Vec<PanelFile>, proxy: Option<Proxy<ShellEvent>>) -> FileList {
        let state = State { opened: named(opened), ..Default::default() };
        FileList { state: Arc::new(Mutex::new(state)), proxy, fixed: Some(files), asker: None }
    }

    pub fn opened(&self) -> Opened {
        lock(&self.state).opened.clone()
    }

    /// The index couldn't be asked last time: Windows Search is off.
    pub fn is_off(&self) -> bool {
        lock(&self.state).is_off
    }

    /// Reads the files opened before, in the background.
    pub fn refresh(&self) {
        let Some(proxy) = self.proxy.clone().filter(|_| self.fixed.is_none()) else { return };
        if std::mem::replace(&mut lock(&self.state).reading, true) {
            return;
        }
        let state = self.state.clone();
        std::thread::spawn(move || {
            let places = Places::here();
            let paths = drawer_win::search::opened_before().into_iter().map(|p| p.to_string_lossy().into_owned());
            let opened = named(paths.filter(|p| !places.is_for_programs(p)).map(PanelFile::new));
            let mut now = lock(&state);
            (now.opened, now.reading) = (opened, false);
            drop(now);
            let _ = proxy.send_event(ShellEvent::PanelChanged);
        });
    }

    /// Asks the index for `typed`, in the background. `used`: how much each was opened from the panel.
    pub fn ask(&mut self, typed: &str, used: HashMap<String, f64>) {
        if let Some(files) = &self.fixed {
            let found = best(typed, files.iter().map(|f| f.path.clone()).collect(), &Places::default(), &used, &self.opened());
            lock(&self.state).found = Some((typed.into(), found));
            if let Some(proxy) = &self.proxy {
                let _ = proxy.send_event(ShellEvent::PanelChanged);
            }
            return;
        }
        let Some(proxy) = self.proxy.clone() else { return };
        let asker = self.asker.get_or_insert_with(|| {
            let (sender, wanted) = channel::<Asked>();
            let state = self.state.clone();
            // It ends with the list, whose sender it waits on.
            std::thread::spawn(move || {
                let places = Places::here();
                while let Ok(mut asked) = wanted.recv() {
                    // Only what was typed last still matters.
                    while let Ok(newer) = wanted.try_recv() {
                        asked = newer;
                    }
                    let answer = drawer_win::search::indexed(&asked.typed);
                    let is_off = answer.is_err();
                    if let Err(why) = &answer {
                        eprintln!("couldn't ask Windows' search index: {why}");
                    }
                    let paths = answer.unwrap_or_default().into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
                    let opened = lock(&state).opened.clone();
                    let files = best(&asked.typed, paths, &places, &asked.used, &opened);
                    let mut now = lock(&state);
                    (now.found, now.is_off) = (Some((asked.typed, files)), is_off);
                    drop(now);
                    let _ = proxy.send_event(ShellEvent::PanelChanged);
                }
            });
            sender
        });
        let _ = asker.send(Asked { typed: typed.into(), used });
    }

    /// What the index found for `typed`, once it has answered.
    pub fn found(&self, typed: &str) -> Option<Vec<PanelFile>> {
        lock(&self.state).found.as_ref().filter(|(asked, _)| asked == typed).map(|(_, files)| files.clone())
    }
}

/// For the harness: a few files to find and preview, in a temporary folder.
pub fn samples() -> Vec<PanelFile> {
    let folder = std::env::temp_dir().join(r"Drawer samples\Documents");
    let _ = std::fs::create_dir_all(folder.join("Invoices 2026"));
    let texts = [
        ("Invoice March.txt", "Invoice 1041\r\n\r\nAcme Ltd\r\n3 desks\r\n1,200.00\r\n"),
        ("Budget 2026.csv", "Item,Cost\r\nDesks,1200\r\nLamps,300\r\n"),
        ("Release notes.txt", "Drawer finds your files.\r\n"),
        ("Invoice April with a rather long name, sent twice to be sure.txt", "Invoice 1042\r\n"),
    ];
    for (name, text) in texts {
        let _ = std::fs::write(folder.join(name), text);
    }
    let photo = image::RgbaImage::from_fn(900, 600, |x, y| image::Rgba([(x * 255 / 900) as u8, (y * 255 / 600) as u8, 180, 255]));
    let _ = photo.save(folder.join("Photo of the invoice.png"));
    let names = texts.iter().map(|(name, _)| *name).chain(["Photo of the invoice.png", "Invoices 2026"]);
    names.map(|name| PanelFile::new(folder.join(name).to_string_lossy())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> Places {
        Places { home: r"C:\Users\me".into(), others: vec![r"C:\Windows".into(), r"C:\Program Files".into(), r"C:\ProgramData".into(), r"C:\Users".into()] }
    }

    #[test]
    fn what_programs_keep_is_left_out() {
        let mine = [r"Documents\Budget.xlsx", "Desktop", r"OneDrive\Notes.txt", r"Buildings\plan.pdf", r"Documents\AppData notes.txt", r"Documents\targets.txt", r"code\a.lnk.txt"];
        for path in mine.map(|p| format!(r"C:\Users\me\{p}")).iter().map(String::as_str).chain([r"D:\Work\plan.pdf", r"c:\users\ME\a.txt", r"C:\Projects\a.txt", r"C:\Windows notes\a.txt"]) {
            assert!(!places().is_for_programs(path), "{path} is the person's");
        }
        let theirs = [r"AppData\Roaming\x.txt", "appdata", ".gitconfig", r"code\.git\config", r"code\node_modules\a\readme.md", r"code\Build\out.txt", r"Documents\~$Budget.xlsx", r"Desktop\Tool.LNK", r"Desktop\desktop.ini"];
        for path in theirs.map(|p| format!(r"C:\Users\me\{p}")).iter().map(String::as_str).chain([r"C:\Users\me", r"C:\Users\other\a.txt", r"C:\Windows\a.txt", r"C:\ProgramData\x\a.txt", r"D:\$RECYCLE.BIN\a.txt"]) {
            assert!(places().is_for_programs(path), "{path} is a program's");
        }
        assert!(!Places::here().is_for_programs(&format!(r"{}\Documents\a.txt", home())));
    }

    #[test]
    fn names_and_folders() {
        let folder = |path: &str| PanelFile::new(path).folder(r"C:\Users\me");
        assert_eq!(PanelFile::new(r"C:\Users\me\Documents\a.txt").name(), "a.txt");
        assert_eq!((folder(r"C:\Users\me\Documents\a.txt"), folder(r"C:\Users\me\a.txt")), (r"~\Documents".into(), "~".into()));
        assert_eq!((folder(r"D:\a.txt"), folder(r"C:\Users\metoo\a.txt")), (r"D:\".into(), r"C:\Users\metoo".into()));
        assert_eq!(["re", "rea", "发票", "发"].map(is_enough), [false, true, true, false]);
    }

    #[test]
    fn the_best_of_what_the_index_found() {
        let at = |name: &str| format!(r"C:\Users\me\Documents\{name}");
        let found = ["My report.txt", "Report 2.txt", "Report 1.txt", "report.pdf", "Rêport", "other.txt", "Report 3.txt", "Report 4.txt"].map(at).to_vec();
        let opened = named([PanelFile::new(at("Report 4.txt")), PanelFile::new(at("Report 3.txt"))]);
        let used = HashMap::from([(PanelFile::new(at("Report 1.txt")).key(), 2.0)]);
        let names: Vec<String> = best(" Report ", found, &places(), &used, &opened).iter().map(|f| f.name().to_string()).collect();
        assert_eq!(names, ["report.pdf", "Rêport", "Report 1.txt", "Report 4.txt", "Report 3.txt", "Report 2.txt", "My report.txt"], "all of the name, used, opened, changed");
        let many = (0..50).map(|i| at(&format!("Report {i}.txt"))).collect();
        assert_eq!(best("rep", many, &places(), &HashMap::new(), &[]).len(), 20);
    }
}
