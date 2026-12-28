//! The apps Drawer's panel can open, and their icons. Both are read in the background and kept:
//! the panel shows what's there, and is told (`ShellEvent::PanelChanged`) when there's more.

use crate::events::ShellEvent;
use drawer_shell::Proxy;
pub use drawer_win::apps::App;
use egui::ColorImage;
use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};

/// An icon of this app, this many pixels wide.
type IconKey = (String, u32);

#[derive(Default)]
struct State {
    apps: Arc<Vec<App>>,
    reading: bool,
    /// `None`: being read, or it has none.
    icons: HashMap<IconKey, Option<Arc<ColorImage>>>,
}

/// By default it has no apps and finds none (tests).
#[derive(Default)]
pub struct AppList {
    state: Arc<Mutex<State>>,
    /// Where to say there's more. Without it nothing is read.
    proxy: Option<Proxy<ShellEvent>>,
    /// It has only the apps it was given.
    fixed: bool,
    icon_reader: Option<Sender<IconKey>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

impl AppList {
    pub fn new(proxy: Proxy<ShellEvent>) -> AppList {
        AppList { proxy: Some(proxy), ..Default::default() }
    }

    /// Only these apps, for the harness and tests.
    pub fn only(apps: Vec<App>, proxy: Option<Proxy<ShellEvent>>) -> AppList {
        let state = State { apps: Arc::new(apps), ..Default::default() };
        AppList { state: Arc::new(Mutex::new(state)), proxy, fixed: true, icon_reader: None }
    }

    /// The apps as last read. The same `Arc` until they change.
    pub fn now(&self) -> Arc<Vec<App>> {
        lock(&self.state).apps.clone()
    }

    /// Reads them again in the background: one may have been installed.
    pub fn refresh(&self) {
        // Files' icons add up, and may change.
        lock(&self.state).icons.retain(|(id, _), _| !id.starts_with(super::files::KEY));
        let Some(proxy) = self.proxy.clone().filter(|_| !self.fixed) else { return };
        if std::mem::replace(&mut lock(&self.state).reading, true) {
            return;
        }
        let state = self.state.clone();
        std::thread::spawn(move || {
            let apps = drawer_win::apps::list();
            let mut now = lock(&state);
            now.reading = false;
            // None at all: Explorer is restarting, say.
            if !apps.is_empty() && *now.apps != apps {
                now.apps = Arc::new(apps);
                drop(now);
                let _ = proxy.send_event(ShellEvent::PanelChanged);
            }
        });
    }

    /// The icon of an app, or of a file by its key among what was used (`file:C:\\…`), if it has been read; otherwise it's read now, in the background.
    pub fn icon(&mut self, id: &str, size: u32) -> Option<Arc<ColorImage>> {
        let key = (id.to_string(), size);
        if let Some(icon) = lock(&self.state).icons.get(&key) {
            return icon.clone();
        }
        let proxy = self.proxy.clone()?;
        let reader = self.icon_reader.get_or_insert_with(|| {
            let (sender, wanted) = channel::<IconKey>();
            let state = self.state.clone();
            // It ends with the list, whose sender it waits on.
            std::thread::spawn(move || {
                for (id, size) in wanted {
                    let icon = match id.strip_prefix(super::files::KEY) {
                        Some(path) => drawer_win::search::icon(path.as_ref(), size),
                        None => drawer_win::apps::icon(&id, size),
                    };
                    let Some(icon) = icon else { continue };
                    let image = ColorImage::from_rgba_premultiplied([icon.width() as usize, icon.height() as usize], icon.as_raw());
                    lock(&state).icons.insert((id, size), Some(Arc::new(image)));
                    let _ = proxy.send_event(ShellEvent::PanelChanged);
                }
            });
            sender
        });
        lock(&self.state).icons.insert(key.clone(), None);
        let _ = reader.send(key);
        None
    }
}

/// For the harness and tests: apps most PCs have.
pub fn samples() -> Vec<App> {
    [
        ("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", ""),
        ("Command Prompt", r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe", r"C:\Windows\System32\cmd.exe"),
        ("File Explorer", "Microsoft.Windows.Explorer", ""),
        ("Microsoft Edge", "MSEdge", r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
        ("Notepad", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", ""),
        ("Settings", "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", ""),
        ("Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", ""),
    ]
    .map(|(name, id, path)| {
        let path = (!path.is_empty()).then(|| std::path::PathBuf::from(path));
        let program = path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned());
        App { id: id.into(), name: name.into(), path, program }
    })
    .into()
}
