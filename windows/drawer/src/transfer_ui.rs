//! Settings › General › Move to another device: Export… and Import… (see `transfer`), drawn
//! in the page under their buttons rather than in a dialog. File dialogs, the password's key
//! (a moment of work) and writing the file run on a worker thread; their answers come back as
//! `ShellEvent`s.
//!
//! - Export: pick the parts, a password (needed when clips go in), then where to save.
//! - Import: pick the file; a locked one asks for its password. Then "Will be imported" lists
//!   the parts, which can be left out, and "Won't be imported" says what stays behind and why,
//!   before anything changes.

use crate::events::ShellEvent;
use crate::host::DrawerCtx;
use crate::settings_window::Parent;
use crate::transfer::{self, Failure, Parts, Preview, TransferFile};
use drawer_shell::Proxy;
use drawer_shell::style::palette;
use drawer_shell::theme::{accent, semibold};
use drawer_shell::widgets::{accent_button, button, card, divider, glyph, note, section, setting_row, switch};
use egui::{RichText, Ui};
use winit::window::WindowId;

enum Panel {
    Export(Export),
    Import(Box<Import>),
}

struct Export {
    parts: Parts,
    password: String,
    repeated: String,
    problem: Option<String>,
    working: bool,
}

struct Import {
    data: std::sync::Arc<Vec<u8>>,
    /// Opened (unlocked, when it has a password).
    file: Option<TransferFile>,
    preview: Option<Preview>,
    parts: Parts,
    password: String,
    problem: Option<String>,
    working: bool,
}

#[derive(Default)]
pub struct TransferUi {
    panel: Option<Panel>,
    /// What the last export or import did.
    done: Option<String>,
    /// A file dialog is open.
    choosing: bool,
    /// A panel just opened: scroll the page to it.
    reveal: bool,
}

fn counted(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

impl TransferUi {
    /// Opens the export panel (the harness).
    pub fn start_export(&mut self) {
        self.panel = Some(Panel::Export(Export { parts: Parts { settings: true, snippets: true, ..Default::default() }, password: String::new(), repeated: String::new(), problem: None, working: false }));
        self.reveal = true;
    }

    /// Opens the import panel for a file's bytes (after the file dialog, or the harness).
    pub fn file_read(&mut self, data: Result<Vec<u8>, String>, proxy: Option<&Proxy<ShellEvent>>, window: WindowId) {
        self.choosing = false;
        match data {
            Ok(data) => {
                let sealed = transfer::is_sealed(&data);
                let data = std::sync::Arc::new(data);
                self.panel = Some(Panel::Import(Box::new(Import { data: data.clone(), file: None, preview: None, parts: Parts::default(), password: String::new(), problem: None, working: !sealed })));
                self.reveal = true;
                self.done = None;
                if !sealed {
                    unlock(data, None, proxy, window);
                }
            }
            Err(e) => self.done = (!e.is_empty()).then_some(e),
        }
    }

    /// The file was opened (or its password was wrong).
    pub fn opened(&mut self, result: Result<TransferFile, Failure>) {
        let Some(Panel::Import(import)) = &mut self.panel else { return };
        import.working = false;
        match result {
            Ok(file) => {
                import.parts = file.parts();
                import.file = Some(file);
                import.problem = None;
            }
            Err(e) => import.problem = Some(e.message().to_string()),
        }
    }

    /// The export was written, or failed.
    pub fn written(&mut self, result: Result<String, String>) {
        self.choosing = false;
        match result {
            Ok(message) => {
                self.panel = None;
                self.done = Some(message);
            }
            Err(e) => {
                if let Some(Panel::Export(export)) = &mut self.panel {
                    export.working = false;
                    export.problem = (!e.is_empty()).then_some(e);
                }
            }
        }
    }

    /// The section on the General page.
    pub fn show(&mut self, ui: &mut Ui, app: &mut DrawerCtx, proxy: Option<&Proxy<ShellEvent>>) {
        if std::mem::take(&mut self.reveal) {
            ui.scroll_to_cursor(Some(egui::Align::TOP));
        }
        section(ui, "Move to another device");
        card(ui, |ui| {
            setting_row(ui, Some(glyph::FOLDER), "Export and import", Some("Your settings, snippets and clips in one file, to open in Drawer on another PC or a Mac"), |ui| {
                let busy = self.choosing || self.panel.as_ref().is_some_and(|p| matches!(p, Panel::Export(e) if e.working) || matches!(p, Panel::Import(i) if i.working));
                ui.add_enabled_ui(!busy, |ui| {
                    if button(ui, None, "Import…").clicked() {
                        self.choose_file(app.window, proxy);
                    }
                    ui.add_space(4.0);
                    if button(ui, None, "Export…").clicked() {
                        self.start_export();
                        self.done = None;
                    }
                });
            });
        });
        match &mut self.panel {
            Some(Panel::Export(_)) => self.export_panel(ui, app, proxy),
            Some(Panel::Import(_)) => {
                self.import_body(ui, app, proxy);
                self.import_buttons(ui, app, proxy);
            }
            None => {}
        }
        if let Some(done) = &self.done {
            note(ui, done);
        }
    }

    pub fn choose_file(&mut self, window: WindowId, proxy: Option<&Proxy<ShellEvent>>) {
        let Some(proxy) = proxy.cloned() else { return };
        self.choosing = true;
        std::thread::spawn(move || {
            let parent = Parent(u64::from(window) as isize);
            let dialog = rfd::AsyncFileDialog::new().set_parent(&parent).add_filter("Drawer export", &[transfer::EXTENSION]);
            let data = match pollster::block_on(dialog.pick_file()) {
                Some(file) => std::fs::read(file.path()).map_err(|e| format!("Couldn't read “{}”: {e}", file.file_name())),
                None => Err(String::new()),
            };
            let _ = proxy.send_event(ShellEvent::TransferRead { window, data });
        });
    }

    fn export_panel(&mut self, ui: &mut Ui, app: &mut DrawerCtx, proxy: Option<&Proxy<ShellEvent>>) {
        let Some(Panel::Export(export)) = &mut self.panel else { return };
        let snippets = app.tools.typemark.library().all().count();
        let store = app.tools.clipmark.store();
        let unpinned = store.list(usize::MAX).iter().filter(|c| c.collection.is_none() && !c.pinned && c.kind != clipmark::model::Kind::Files).count();
        ui.add_space(4.0);
        ui.label(semibold("What to export", 13.0).color(palette(ui).text));
        card(ui, |ui| {
            part_row(ui, "Settings", "Appearance, tools and their options, shortcuts", &mut export.parts.settings, true);
            divider(ui);
            part_row(ui, "Snippets", &counted(snippets, "snippet"), &mut export.parts.snippets, true);
            divider(ui);
            part_row(ui, "Pinned clips and collections", "Text and images, not copied files", &mut export.parts.kept, true);
            divider(ui);
            part_row(ui, "The rest of the clipboard history", &format!("{}, without copied files", counted(unpinned, "clip")), &mut export.parts.history, true);
        });
        card(ui, |ui| {
            ui.add_space(8.0);
            password_field(ui, &mut export.password, "Password");
            ui.add_space(4.0);
            ui.add_enabled_ui(!export.password.is_empty(), |ui| password_field(ui, &mut export.repeated, "Repeat it"));
            ui.add_space(8.0);
        });
        let password_problem = password_problem(export);
        let hint = if export.password.is_empty() { "Optional here. Without one, anyone with the file can read it." } else { "You'll need it to import the file. It can't be recovered." };
        let warning = export.problem.clone().or(password_problem.clone());
        let p = palette(ui);
        ui.label(RichText::new(warning.as_deref().unwrap_or(hint)).size(12.0).color(if export.problem.is_some() { p.warning } else { p.text_secondary }));
        let ready = !export.parts.is_empty() && password_problem.is_none() && !export.working;
        let (mut cancel, mut started) = (false, false);
        ui.horizontal(|ui| {
            if ui.add_enabled_ui(ready, |ui| accent_button(ui, None, "Export…")).inner.clicked()
                && let Some(proxy) = proxy.cloned()
            {
                export.working = true;
                export.problem = None;
                started = true;
                let file = transfer::gather(export.parts, app.tools);
                let password = (!export.password.is_empty()).then(|| export.password.clone());
                let window = app.window;
                std::thread::spawn(move || {
                    let parent = Parent(u64::from(window) as isize);
                    let t = drawer_win::files::LocalTime::now();
                    let name = format!("Drawer {:04}-{:02}-{:02}.{}", t.year, t.month, t.day, transfer::EXTENSION);
                    let dialog = rfd::AsyncFileDialog::new().set_parent(&parent).set_file_name(&name).add_filter("Drawer export", &[transfer::EXTENSION]);
                    let result = match pollster::block_on(dialog.save_file()) {
                        // Off the UI thread: the password's key takes a moment, and images can be big.
                        Some(target) => file
                            .encoded(password.as_deref())
                            .map_err(|e| format!("Couldn't export: {}", e.message()))
                            .and_then(|bytes| write_whole(target.path(), &bytes).map_err(|e| format!("Couldn't export: {e}")))
                            .map(|_| format!("Exported to “{}”.", target.file_name())),
                        None => Err(String::new()),
                    };
                    let _ = proxy.send_event(ShellEvent::TransferWritten { window, result });
                });
            }
            if button(ui, None, "Cancel").clicked() {
                cancel = true;
            }
            if export.working {
                ui.spinner();
            }
        });
        self.choosing |= started;
        if cancel {
            self.panel = None;
        }
    }

    /// A file was chosen, and hasn't been imported or cancelled yet.
    pub fn importing(&self) -> bool {
        matches!(self.panel, Some(Panel::Import(_)))
    }

    pub fn choosing(&self) -> bool {
        self.choosing
    }

    /// What the last import did, or why the file couldn't be read.
    pub fn said(&self) -> Option<&str> {
        self.done.as_deref()
    }

    pub fn cancel_import(&mut self) {
        self.panel = None;
    }

    /// What going on with the import does now, and whether it can.
    pub fn next_import_step(&self) -> (&'static str, bool) {
        match &self.panel {
            Some(Panel::Import(i)) if i.file.is_some() => ("Import", !i.parts.is_empty()),
            Some(Panel::Import(i)) => ("Unlock", transfer::is_sealed(&i.data) && !i.password.is_empty() && !i.working),
            _ => ("Import", false),
        }
    }

    /// Unlocks the file, or imports what was picked. True once it's imported.
    pub fn go_on_importing(&mut self, app: &mut DrawerCtx, proxy: Option<&Proxy<ShellEvent>>) -> bool {
        let Some(Panel::Import(import)) = &mut self.panel else { return false };
        import.problem = None;
        let Some(file) = &import.file else {
            import.working = true;
            unlock(import.data.clone(), Some(import.password.clone()), proxy, app.window);
            return false;
        };
        match transfer::apply(file, import.parts, app.tools) {
            Ok(result) => {
                self.done = Some(result.message());
                self.panel = None;
                true
            }
            Err(e) => {
                import.problem = Some(format!("Couldn't import: {e} Nothing was changed."));
                false
            }
        }
    }

    fn import_buttons(&mut self, ui: &mut Ui, app: &mut DrawerCtx, proxy: Option<&Proxy<ShellEvent>>) {
        let (label, ready) = self.next_import_step();
        ui.horizontal(|ui| {
            if ui.add_enabled_ui(ready, |ui| accent_button(ui, None, label)).inner.clicked() {
                self.go_on_importing(app, proxy);
            }
            if button(ui, None, "Cancel").clicked() {
                self.cancel_import();
            }
            if matches!(&self.panel, Some(Panel::Import(i)) if i.working) {
                ui.spinner();
            }
        });
    }

    /// The password a locked file needs, then what will and won't be imported.
    pub fn import_body(&mut self, ui: &mut Ui, app: &mut DrawerCtx, proxy: Option<&Proxy<ShellEvent>>) {
        let Some(Panel::Import(import)) = &mut self.panel else { return };
        let p = palette(ui);
        ui.add_space(4.0);
        if import.file.is_none() {
            if transfer::is_sealed(&import.data) {
                ui.label(semibold("This file is locked", 13.0).color(p.text));
                card(ui, |ui| {
                    ui.add_space(8.0);
                    let response = password_field(ui, &mut import.password, "Password");
                    ui.add_space(8.0);
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !import.password.is_empty() && !import.working {
                        import.working = true;
                        unlock(import.data.clone(), Some(import.password.clone()), proxy, app.window);
                    }
                });
                note(ui, "The password it was exported with.");
            }
            if let Some(problem) = &import.problem {
                ui.label(RichText::new(problem).size(12.0).color(p.warning));
            }
        } else if let Some(file) = import.file.clone() {
            let preview = import.preview.get_or_insert_with(|| transfer::preview(&file, app.tools)).clone();
            let there = file.parts();
            ui.label(semibold("Will be imported", 13.0).color(p.text));
            note(ui, &format!("From {}, exported {}", if file.from_mac() { "a Mac" } else { "Windows" }, local_date(file.exported)));
            card(ui, |ui| {
                let mut rows = 0;
                let mut row = |ui: &mut Ui, title: &str, detail: &str, on: &mut bool| {
                    if rows > 0 {
                        divider(ui);
                    }
                    rows += 1;
                    part_row(ui, title, detail, on, true);
                };
                if there.settings {
                    let mut detail = "Replaces the ones here.".to_string();
                    if !preview.turns_on.is_empty() {
                        detail.push_str(&format!(" Turns on {}.", preview.turns_on.join(" and ")));
                    }
                    if !preview.turns_off.is_empty() {
                        detail.push_str(&format!(" Turns off {}.", preview.turns_off.join(" and ")));
                    }
                    row(ui, "Settings", &detail, &mut import.parts.settings);
                }
                if there.snippets {
                    row(ui, "Snippets", &format!("{} new, added to yours", preview.new_snippets), &mut import.parts.snippets);
                }
                if there.kept {
                    row(ui, "Pinned clips and collections", &format!("{}, {}", counted(preview.new_pinned, "new pinned clip"), counted(preview.new_collections, "new collection")), &mut import.parts.kept);
                }
                if there.history {
                    row(ui, "The rest of the clipboard history", &counted(preview.new_history, "new clip"), &mut import.parts.history);
                }
            });
            let notes = transfer::left_out(&file, import.parts, &preview);
            if !notes.is_empty() {
                ui.add_space(4.0);
                ui.label(semibold("Won't be imported", 13.0).color(p.text));
                card(ui, |ui| {
                    for (i, n) in notes.iter().enumerate() {
                        if i > 0 {
                            divider(ui);
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new(&n.title).size(14.0).color(p.text));
                        ui.add(egui::Label::new(RichText::new(&n.why).size(12.0).color(p.text_secondary)).wrap());
                        ui.add_space(6.0);
                    }
                });
            }
            if let Some(problem) = &import.problem {
                ui.label(RichText::new(problem).size(12.0).color(p.warning));
            }
        }
    }
}

/// Opens `data` (with `password`) on a worker thread: the key takes a moment.
fn unlock(data: std::sync::Arc<Vec<u8>>, password: Option<String>, proxy: Option<&Proxy<ShellEvent>>, window: WindowId) {
    let Some(proxy) = proxy.cloned() else { return };
    std::thread::spawn(move || {
        let result = TransferFile::decode(&data, password.as_deref());
        let _ = proxy.send_event(ShellEvent::TransferOpened { window, result: Box::new(result) });
    });
}

/// Why it can't be exported yet, once there's something to say.
fn password_problem(export: &Export) -> Option<String> {
    if export.password.is_empty() {
        return export.parts.needs_password().then(|| "Clips can hold anything you copied, so they need a password.".to_string());
    }
    if export.password.chars().count() < transfer::SHORTEST_PASSWORD {
        return Some(format!("Use at least {} characters.", transfer::SHORTEST_PASSWORD));
    }
    (export.password != export.repeated).then(|| "Type the same password twice.".to_string())
}

/// A part to export or import, with a switch.
fn part_row(ui: &mut Ui, title: &str, detail: &str, on: &mut bool, enabled: bool) {
    setting_row(ui, None, title, Some(detail), |ui| ui.add_enabled_ui(enabled, |ui| switch(ui, on, accent())));
}

fn password_field(ui: &mut Ui, text: &mut String, hint: &str) -> egui::Response {
    ui.add(egui::TextEdit::singleline(text).password(true).hint_text(hint).desired_width(f32::INFINITY))
}

/// Writes to a temporary file beside `path`, then renames it over: a failed export leaves no
/// half-written file.
fn write_whole(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("drawer-partial");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// "21 Dec 2026, 14:05", in local time.
fn local_date(ms: i64) -> String {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // FILETIME counts 100 ns from 1601.
    let ticks = (ms.max(0) as u64 + 11_644_473_600_000) * 10_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let ok = unsafe { FileTimeToSystemTime(&ft, &mut utc).is_ok() && SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_ok() };
    if !ok {
        return "on an unknown date".into();
    }
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {} {}, {:02}:{:02}", local.wDay, MONTHS[(local.wMonth.clamp(1, 12) - 1) as usize], local.wYear, local.wHour, local.wMinute)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_asks_for_a_password_only_when_needed() {
        let mut e = Export { parts: Parts { settings: true, ..Default::default() }, password: String::new(), repeated: String::new(), problem: None, working: false };
        assert_eq!(password_problem(&e), None, "settings alone: optional");
        e.parts.history = true;
        assert!(password_problem(&e).unwrap().contains("need a password"));
        e.password = "short".into();
        assert!(password_problem(&e).unwrap().contains("at least 8"));
        e.password = "long enough".into();
        assert!(password_problem(&e).unwrap().contains("twice"));
        e.repeated = "long enough".into();
        assert_eq!(password_problem(&e), None);
        assert!(local_date(0).contains("1970") || local_date(0).contains("1969"));
    }
}
