//! The debug harness. `Drawer.exe --debug-…` runs one part of Drawer or of a tool, without the
//! tray, shortcuts, links or real settings:
//!
//! - `--debug-settings 0-8 [--grab-to file.png] [--show-in-captures] [--quit-after S]`: the
//!   Settings window on General, Appearance, Cropmark, Clipmark, Typemark, Screenmark, Shortcuts, Sync or About, over sample tools
//!   (default settings, a sample history in memory, a local "Open at login"). Prints
//!   `WINDOW x,y,w,h "Drawer Settings" … HWND n`; `--grab-to` saves an image of it.
//!   `--theme light|dark` and `--accent teal` (any of Settings' names) set the appearance.
//!   `--transfer export`, or `--transfer import --file f.drawer`, opens General's Export or
//!   Import panel (Import works on the sample tools: nothing real changes).
//!   `--update 1.3.0 [--update-state checking|downloading|installing|failed]`, or `--update-state newest|idle`: About with that
//!   known about new versions. Nothing is looked for or installed.
//!   `--sync off|waiting|found|on|syncing|again|failed|leaving|versions`: page 7 in that state, over
//!   samples. Nothing signs in or syncs.
//!   `--lose-gpu-after S` destroys the shared graphics device then, as a driver reset would.
//!   Prints `GPU generation N` as Settings' device changes: 0 means it shares the device the
//!   tools made, and a new number after a loss means it recovered.
//!   With `6 --actions`, the Shortcuts page lists every text action and its shortcut. `--scroll
//!   400` starts that far down the page.
//! - `--debug-launcher [--query rec] [--tool cropmark] [--recording running|paused] [--used] [--real] [--preview] [--texts]`:
//!   the panel that opens Drawer, over the same sample tools, a few sample apps and files, with
//!   `--debug-settings`' other flags. `--used`: as if some were used before. `--real`: this PC's
//!   apps and files. `--preview`: with the first file beside the list (`--query invoice`).
//!   `--texts`: finding snippets and clips too, which are samples. Choosing something only prints `CHOSE capture-area`.
//! - `--debug-welcome welcome|import|tools|permissions|ready`: a step of the welcome window a new
//!   install starts with, over the same sample tools, with `--debug-settings`' other flags.
//!   `import` needs `--file f.drawer`. `welcome --sync waiting|found|on|syncing`: after Continue with
//!   "Sync with my other devices".
//! - `--debug-popup`, `--debug-actions`, `--debug-read`: Clipmark's (see `clipmark::debug`).
//! - `--debug-snippets`, `--debug-expand`, `--debug-form`: Typemark's (see `typemark::debug`).
//! - `--debug-record`, `--debug-record-check`, `--debug-video`, `--debug-video-finish`, `--debug-compress`: Screenmark's (see `screenmark::debug`).
//! - Every other `--debug-…` flag is Cropmark's (see `cropmark::debug`).

use crate::app::Drawer;
use crate::events::DrawerEvent;
use crate::settings_window::Page;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use winit::event_loop::EventLoop;

pub fn run(args: &[String]) -> i32 {
    let Some(flag) = args.iter().find(|a| a.starts_with("--debug-")).cloned() else { return 2 };
    // `--theme` and `--accent` (Settings' names) style every harness's windows.
    let mut look = crate::settings::DrawerSettings::default();
    if let Some(theme) = value(args, "--theme").and_then(|s| serde_json::from_str(&format!("\"{s}\"")).ok()) {
        look.theme = theme;
    }
    if let Some(accent) = value(args, "--accent").and_then(|s| serde_json::from_str(&format!("\"{s}\"")).ok()) {
        look.accent = accent;
    }
    drawer_shell::theme::set_appearance(look.appearance());
    match flag.as_str() {
        "--debug-settings" | "--debug-launcher" | "--debug-welcome" => settings(args),
        "--debug-popup" | "--debug-actions" | "--debug-read" => clipmark::run_debug(args),
        "--debug-snippets" | "--debug-expand" | "--debug-form" | "--debug-search" => typemark::run_debug(args),
        "--debug-screenmark" | "--debug-export" | "--debug-compress" | "--debug-record" | "--debug-record-check" | "--debug-video" | "--debug-video-finish" => screenmark::run_debug(args),
        _ => cropmark::run_debug(args),
    }
}

fn value(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
}

/// The Settings window, or the panel (`--debug-launcher`).
fn settings(args: &[String]) -> i32 {
    let page = value(args, "--debug-settings").and_then(|s| s.parse::<usize>().ok()).and_then(|n| Page::ALL.get(n).copied());
    let panel = args.iter().any(|a| a == "--debug-launcher").then(|| {
        let tool = value(args, "--tool").and_then(|t| Page::ALL.into_iter().find(|p| p.title().eq_ignore_ascii_case(&t)));
        let mut panel = crate::launcher::Launcher::showing(&value(args, "--query").unwrap_or_default(), tool);
        panel.preview_first_file = args.iter().any(|a| a == "--preview");
        panel.pretend_recording = value(args, "--recording").map(|state| state == "paused");
        panel
    });
    let step = value(args, "--debug-welcome").and_then(|s| serde_json::from_str(&format!("\"{}\"", s.replace("import", "welcome"))).ok());
    let import = if value(args, "--debug-welcome").as_deref() == Some("import") {
        let Some(Ok(data)) = value(args, "--file").map(std::fs::read) else {
            eprintln!("--debug-welcome import needs --file path.drawer");
            return 2;
        };
        Some(data)
    } else {
        None
    };
    if args.iter().any(|a| a == "--debug-welcome") && step.is_none() {
        eprintln!("--debug-welcome needs welcome, import, tools, permissions or ready");
        return 2;
    }
    if page.is_none() && panel.is_none() && step.is_none() {
        eprintln!("--debug-settings needs a page number 0-8 (General, Appearance, Cropmark, Clipmark, Typemark, Screenmark, Shortcuts, Sync, About)");
        return 2;
    }
    drawer_win::exclude::set_show_in_captures(args.iter().any(|a| a == "--show-in-captures"));
    let quit_after = value(args, "--quit-after").and_then(|s| s.parse::<f32>().ok()).unwrap_or(5.0);
    let event_loop = match EventLoop::<DrawerEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let mut drawer = Drawer::new(event_loop.create_proxy(), false);
    // `--theme system|light|dark`, `--accent magenta|teal|windows|…` (the settings' names).
    if let Some(theme) = value(args, "--theme").and_then(|s| serde_json::from_str(&format!("\"{s}\"")).ok()) {
        drawer.tools.settings.theme = theme;
    }
    if let Some(accent) = value(args, "--accent").and_then(|s| serde_json::from_str(&format!("\"{s}\"")).ok()) {
        drawer.tools.settings.accent = accent;
    }
    drawer_shell::theme::set_appearance(drawer.tools.settings.appearance());
    let (area, _) = drawer_win::input::work_area_at(0, 0);
    let at = (area.left + 40, area.top + 40);
    if step.is_some() {
        drawer.tools.updates.on = true;
    }
    drawer.tools.settings.welcome = step;
    drawer.welcome_at_start = step.map(|_| at);
    drawer.transfer_at_start = import.map(Some);
    drawer.open_at_start = page.map(|page| (page, at));
    drawer.show_actions_at_start = args.iter().any(|a| a == "--actions");
    drawer.scroll_at_start = value(args, "--scroll").and_then(|s| s.parse::<f32>().ok());
    drawer.launcher_at_start = panel.map(|panel| (panel, at));
    if drawer.launcher_at_start.is_some() {
        use crate::panel::apps::{AppList, samples};
        use crate::panel::files::{self, FileList};
        use crate::panel::preview::Previews;
        let proxy = drawer_shell::Proxy::mapped(event_loop.create_proxy(), DrawerEvent::Shell);
        let texts = args.iter().any(|a| a == "--texts");
        (drawer.tools.settings.panel_snippets, drawer.tools.settings.panel_clips) = (texts, texts);
        let panel = &mut drawer.tools.panel;
        panel.previews = Previews::new(proxy.clone());
        if args.iter().any(|a| a == "--real") {
            (panel.apps, panel.files) = (AppList::new(proxy.clone()), FileList::new(proxy));
        } else {
            let files = files::samples();
            let opened = files.iter().take(1).cloned().collect();
            (panel.apps, panel.files) = (AppList::only(samples(), Some(proxy.clone())), FileList::only(files, opened, Some(proxy)));
        }
    }
    if args.iter().any(|a| a == "--used") {
        for (i, key) in ["record-area", "app:MSEdge", "history", "app:Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"].iter().enumerate() {
            drawer.tools.panel.used.note(key, crate::panel::usage::now() + i as f64 / 1000.0);
        }
    }
    drawer.report_window = true;
    let version = value(args, "--update");
    let state = value(args, "--update-state");
    if version.is_some() || state.is_some() {
        use crate::updates::{State, Updates};
        let state = match state.as_deref() {
            Some("checking") => State::Checking,
            Some("newest") => State::Newest,
            Some("downloading") => State::Downloading(0.42),
            Some("installing") => State::Installing,
            Some("failed") => State::Failed("Couldn't update: there's no connection to the server.".into()),
            _ => State::Idle,
        };
        drawer.tools.updates = Updates::pretend(state, version.as_deref());
    }
    if let Some(state) = value(args, "--sync") {
        match crate::sync::runner::Sync::pretend(&state) {
            Some(sync) => (drawer.tools.sync, drawer.sync_at_start) = (sync, Some(state)),
            None => {
                eprintln!("--sync doesn't know {state}");
                return 2;
            }
        }
    }
    match value(args, "--transfer").as_deref() {
        Some("export") => drawer.transfer_at_start = Some(None),
        Some("import") => match value(args, "--file").map(std::fs::read) {
            Some(Ok(data)) => drawer.transfer_at_start = Some(Some(data)),
            _ => {
                eprintln!("--transfer import needs --file path.drawer");
                return 2;
            }
        },
        Some(other) => {
            eprintln!("--transfer takes export or import, not {other}");
            return 2;
        }
        None => {}
    }
    drawer.grab_to = value(args, "--grab-to").map(PathBuf::from);
    drawer.quit_at = Some(Instant::now() + Duration::from_secs_f32(quit_after));
    drawer.lose_gpu_at = value(args, "--lose-gpu-after").and_then(|s| s.parse::<f32>().ok()).map(|s| Instant::now() + Duration::from_secs_f32(s));
    match event_loop.run_app(&mut drawer) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
