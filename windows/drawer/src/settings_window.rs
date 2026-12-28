//! Drawer's Settings window: General (sign-in, which tools are on), Appearance (theme and
//! accent, for every tool), Cropmark, Clipmark, Typemark, Screenmark, Shortcuts (every tool's, with the
//! recorder), Sync (`sync_ui`), About.
//!
//! Windows 11 Settings is the model: a sidebar of pages, then each setting as its own row in
//! a card (an icon, a title, a one-line description, its control on the right). The accent
//! marks only switches, radio buttons, the chosen page and the shortcut being recorded.

use crate::panel::web::WebSearch;
use crate::events::ShellEvent;
use crate::host::{DrawerCtx, DrawerUi, UiWindow};
use clipmark::app::ClipKey;
use clipmark::settings::{DEFAULT_ACTIONS_SHORTCUT, DEFAULT_SHORTCUT, MAX_CLIPS_CHOICES, WIN_V};
use cropmark::app::commands::Command;
use cropmark::annotations::model::Tool;
use cropmark::settings::AfterCapture;
use cropmark::settings::shortcuts::{PRINT_SCREEN_WARNING, Shortcut, shortcut_warning};
use drawer_shell::Proxy;
use crate::settings::{AccentChoice, DEFAULT_OPEN_SHORTCUT};
use clipmark::actions::Action;
use drawer_shell::recorder::{Recorded, Recorder, RecorderResult};
use drawer_shell::theme::{ThemeChoice, accent};
use drawer_shell::style::palette;
use drawer_shell::theme::semibold;
use drawer_shell::widgets::{accent_button, button, card, divider, glyph, nav_item, note, page_title, radio_mark, radio_row, section, selected_fill, setting_row, shortcut_keys, switch};
use egui::{Color32, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use screenmark::app::RecKey;
use std::path::PathBuf;
use winit::event::WindowEvent;

/// Client size in points when it opens; the window scales it by the monitor's scale. It can
/// be resized; pages scroll.
pub const WIDTH: f32 = 900.0;
pub const HEIGHT: f32 = 640.0;
/// The smallest it can be made.
pub const MIN_SIZE: (f32, f32) = (720.0, 460.0);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    General,
    Appearance,
    Cropmark,
    Clipmark,
    Typemark,
    Screenmark,
    Shortcuts,
    Sync,
    About,
}

impl Page {
    pub const ALL: [Page; 9] = [Page::General, Page::Appearance, Page::Cropmark, Page::Clipmark, Page::Typemark, Page::Screenmark, Page::Shortcuts, Page::Sync, Page::About];

    pub fn title(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Appearance => "Appearance",
            Page::Cropmark => "Cropmark",
            Page::Clipmark => "Clipmark",
            Page::Typemark => "Typemark",
            Page::Screenmark => "Screenmark",
            Page::Shortcuts => "Shortcuts",
            Page::Sync => "Sync",
            Page::About => "About",
        }
    }

    /// The page's icon in the sidebar (Segoe Fluent Icons).
    pub fn glyph(self) -> char {
        match self {
            Page::General => glyph::SETTINGS,
            Page::Appearance => glyph::COLOR,
            Page::Cropmark => glyph::CROP,
            Page::Clipmark => glyph::CLIPBOARD,
            Page::Typemark => glyph::FONT,
            Page::Screenmark => glyph::VIDEO,
            Page::Shortcuts => glyph::KEYBOARD,
            Page::Sync => glyph::CLOUD,
            Page::About => glyph::INFO,
        }
    }

    /// Whether the page is shown: a tool's page only while that tool is on.
    pub fn shown(self, tools: &crate::settings::DrawerSettings) -> bool {
        match self {
            Page::Cropmark => tools.cropmark,
            Page::Clipmark => tools.clipmark,
            Page::Typemark => tools.typemark,
            Page::Screenmark => tools.screenmark,
            _ => true,
        }
    }
}

/// A shortcut row in Settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    /// Drawer's own: opens its panel.
    Open,
    Cropmark(Command),
    /// Clipmark's history shortcut.
    Clipmark,
    /// Clipmark's Text actions shortcut.
    TextActions,
    /// One text action's.
    Action(Action),
    /// Typemark's pause shortcut.
    Typemark,
    /// Typemark's search popup shortcut.
    TypemarkSearch,
    Screenmark(RecKey),
}


fn recording_shortcut(settings: &mut screenmark::settings::Settings, key: RecKey) -> &mut Option<Shortcut> {
    match key {
        RecKey::Area => &mut settings.area_shortcut,
        RecKey::Screen => &mut settings.screen_shortcut,
        RecKey::Pause => &mut settings.pause_shortcut,
    }
}

impl Row {
    fn all() -> impl Iterator<Item = Row> {
        [Row::Open, Row::Clipmark, Row::TextActions, Row::Typemark, Row::TypemarkSearch]
            .into_iter()
            .chain(Command::ALL.into_iter().map(Row::Cropmark))
            .chain(RecKey::ALL.into_iter().map(Row::Screenmark))
            .chain(Action::ALL.into_iter().map(Row::Action))
    }

    fn shortcut(self, tools: &mut crate::host::Tools) -> Option<Shortcut> {
        match self {
            Row::Open => tools.settings.open_shortcut,
            Row::Cropmark(c) => tools.cropmark.settings().shortcut(c),
            Row::Clipmark => tools.clipmark.settings().shortcut,
            Row::TextActions => tools.clipmark.settings().actions_shortcut,
            Row::Action(a) => tools.clipmark.settings().action_shortcuts.get(&a).copied(),
            Row::Typemark => tools.typemark.settings().pause_shortcut,
            Row::TypemarkSearch => tools.typemark.settings().search_shortcut,
            Row::Screenmark(key) => *recording_shortcut(tools.screenmark.settings_mut(), key),
        }
    }

    fn set(self, tools: &mut crate::host::Tools, s: Option<Shortcut>) {
        match self {
            Row::Open => tools.settings.open_shortcut = s,
            Row::Cropmark(c) => tools.cropmark.settings_mut().set_shortcut(c, s),
            Row::Clipmark => tools.clipmark.settings_mut().shortcut = s,
            Row::TextActions => tools.clipmark.settings_mut().actions_shortcut = s,
            Row::Action(a) => {
                let all = &mut tools.clipmark.settings_mut().action_shortcuts;
                match s {
                    Some(s) => all.insert(a, s),
                    None => all.remove(&a),
                };
            }
            Row::Typemark => tools.typemark.settings_mut().pause_shortcut = s,
            Row::TypemarkSearch => tools.typemark.settings_mut().search_shortcut = s,
            Row::Screenmark(key) => *recording_shortcut(tools.screenmark.settings_mut(), key) = s,
        }
    }
}

/// Records `s` for `row`, taking the same combination away from any other row (in any tool),
/// as Cropmark always did between its own commands.
pub fn assign_shortcut(tools: &mut crate::host::Tools, row: Row, s: Option<Shortcut>) {
    if s.is_some() {
        for other in Row::all().filter(|r| *r != row) {
            if other.shortcut(tools) == s {
                other.set(tools, None);
            }
        }
    }
    row.set(tools, s);
    tools.shortcuts_changed();
}

/// The Shortcuts page's Restore defaults.
fn restore_default_shortcuts(tools: &mut crate::host::Tools) {
    tools.settings.open_shortcut = Some(DEFAULT_OPEN_SHORTCUT);
    tools.cropmark.settings_mut().restore_default_shortcuts();
    tools.clipmark.settings_mut().shortcut = Some(DEFAULT_SHORTCUT);
    tools.clipmark.settings_mut().actions_shortcut = Some(DEFAULT_ACTIONS_SHORTCUT);
    tools.clipmark.settings_mut().action_shortcuts.clear();
    tools.typemark.settings_mut().pause_shortcut = None;
    tools.typemark.settings_mut().search_shortcut = None;
    tools.screenmark.settings_mut().restore_default_shortcuts();
    tools.shortcuts_changed();
}

pub struct SettingsWindow {
    page: Page,
    recorder: Recorder<Row>,
    print_screen_setting: Option<u32>,
    proxy: Option<Proxy<ShellEvent>>,
    choosing_folder: bool,
    /// The tool whose save folder is being chosen.
    folder_for: Page,
    icon: Option<(u32, egui::TextureHandle)>,
    /// The ignored apps being edited, one per line.
    ignored_apps: Option<String>,
    /// Typemark's excluded apps being edited, one per line.
    excluded_apps: Option<String>,
    /// "Clear History" was clicked once: ask again.
    confirm_clear: bool,
    /// A collection's Delete was clicked once: ask again.
    confirm_delete: Option<i64>,
    /// Win+V was just turned off: say when Windows takes it back.
    win_v_turned_off: bool,
    /// And Win+S.
    win_s_turned_off: bool,
    /// The Shortcuts page lists each text action, to give it a shortcut.
    pub(crate) show_actions: bool,
    /// Harness: start scrolled down this far.
    pub(crate) scroll_to: Option<f32>,
    /// The last thing that failed, shown on the page (cleared when the page changes).
    problem: Option<String>,
    /// Settings › General › Move to another device.
    pub(crate) transfer: crate::transfer_ui::TransferUi,
    pub(crate) sync: crate::sync_ui::SyncUi,
    /// Whether Drawer has the permission to work over administrator apps.
    ui_access: bool,
    /// Its install is under way (Windows is asking, or it's copying).
    access_busy: bool,
}

impl SettingsWindow {
    pub fn new(page: Page) -> Self {
        SettingsWindow {
            page,
            recorder: Recorder::default(),
            print_screen_setting: cropmark::app::registry::print_screen_setting(),
            proxy: None,
            choosing_folder: false,
            folder_for: page,
            icon: None,
            ignored_apps: None,
            excluded_apps: None,
            confirm_clear: false,
            confirm_delete: None,
            win_v_turned_off: false,
            win_s_turned_off: false,
            show_actions: false,
            scroll_to: None,
            problem: None,
            transfer: Default::default(),
            sync: Default::default(),
            ui_access: drawer_win::access::has_ui_access(),
            access_busy: false,
        }
    }

    /// The install for the permission didn't happen: `None` when the person said no.
    pub fn access_failed(&mut self, why: Option<String>) {
        self.access_busy = false;
        self.problem = why.map(|w| format!("Couldn't turn on working over administrator apps: {w}"));
    }

    /// Settings › General › Permissions, as on the Mac: what Drawer may do that Windows has to
    /// allow. One here: working over apps that run as administrator.
    fn permissions(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        section(ui, "Permissions");
        if permission_card(ui, self.ui_access, self.access_busy) {
            self.access_busy = true;
            self.problem = None;
            app.events.push(ShellEvent::SetUpAccess);
        }
        if !self.ui_access {
            note(ui, "Windows asks once for an administrator's approval. Drawer then moves to C:\\Program Files\\Drawer, adds itself to Start and restarts.");
        }
    }

    /// Needed for the folder picker's answer to find its way back.
    pub fn with_proxy(mut self, proxy: Proxy<ShellEvent>) -> Self {
        self.proxy = Some(proxy);
        self
    }

    pub fn page(&self) -> Page {
        self.page
    }

    pub fn set_page(&mut self, page: Page) {
        if self.page != page {
            self.page = page;
            self.print_screen_setting = cropmark::app::registry::print_screen_setting();
            self.confirm_clear = false;
            self.problem = None;
            self.sync = Default::default();
        }
    }

    pub fn recording(&self) -> Option<Row> {
        self.recorder.recording()
    }

    pub fn folder_picked(&mut self, path: Option<PathBuf>, tools: &mut crate::host::Tools) {
        self.choosing_folder = false;
        if let Some(path) = path {
            match self.folder_for {
                Page::Screenmark => tools.screenmark.settings_mut().save_folder = path,
                _ => tools.cropmark.settings_mut().save_folder = path,
            }
        }
    }

    fn start_recording(&mut self, row: Row, app: &mut DrawerCtx) {
        if self.recorder.start(row) {
            app.tools.pause_shortcuts(true);
        }
    }

    fn stop_recording(&mut self, app: &mut DrawerCtx) {
        if self.recorder.stop() {
            app.tools.pause_shortcuts(false);
        }
    }

    /// When the row being recorded is no longer shown the recording ends, so the global
    /// shortcuts come back.
    fn stop_recording_out_of_sight(&mut self, app: &mut DrawerCtx) {
        let Some(row) = self.recorder.recording() else { return };
        let listed = !matches!(row, Row::Action(_)) || (self.show_actions && app.tools.clipmark.settings().text_actions);
        if self.page != Page::Shortcuts || !listed {
            self.stop_recording(app);
        }
    }

    /// The page shown, moved to General if its tool was switched off.
    fn visible_page(&mut self, app: &DrawerCtx) {
        if !self.page.shown(&app.tools.settings) {
            self.set_page(Page::General);
        }
    }

    /// Asks for the save folder of the tool whose page is shown.
    fn choose_folder(&mut self, app: &mut DrawerCtx) {
        let Some(proxy) = self.proxy.clone() else { return };
        if self.choosing_folder {
            return;
        }
        self.choosing_folder = true;
        self.folder_for = self.page;
        let window = app.window;
        let folder = match self.page {
            Page::Screenmark => app.tools.screenmark.settings().save_folder.clone(),
            _ => app.tools.cropmark.settings().save_folder.clone(),
        };
        std::thread::spawn(move || {
            // On Windows a winit window id is its HWND.
            let parent = Parent(u64::from(window) as isize);
            let dialog = rfd::AsyncFileDialog::new().set_directory(&folder).set_parent(&parent);
            let path = pollster::block_on(dialog.pick_folder()).map(|f| f.path().to_path_buf());
            let _ = proxy.send_event(ShellEvent::FolderChosen { window, path });
        });
    }

    // ---- drawing ----

    /// The sidebar: one item per page shown.
    fn sidebar(&mut self, ui: &mut Ui, app: &DrawerCtx) {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(4.0);
        for page in Page::ALL.into_iter().filter(|p| p.shown(&app.tools.settings)) {
            if nav_item(ui, page.glyph(), page.title(), self.page == page).clicked() {
                self.set_page(page);
            }
        }
    }

    fn problem_line(&self, ui: &mut Ui) {
        if let Some(p) = &self.problem {
            ui.label(RichText::new(p).size(12.0).color(palette(ui).warning));
        }
    }

    fn general(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        page_title(ui, "General");
        self.permissions(ui, app);
        section(ui, "Startup");
        card(ui, |ui| {
            let mut login = app.tools.login.get();
            let clicked = setting_row(ui, Some(glyph::POWER), "Open at login", Some("Start Drawer when you sign in to Windows"), |ui| switch(ui, &mut login, accent()));
            if clicked && let Err(e) = app.tools.login.set(login) {
                self.problem = Some(format!("Couldn't change Open at login: {e}"));
            }
        });
        section(ui, "Tools");
        card(ui, |ui| {
            let mut crop = app.tools.settings.cropmark;
            if setting_row(ui, Some(glyph::CROP), "Cropmark", Some("Screenshots and markup"), |ui| switch(ui, &mut crop, accent())) {
                app.tools.set_cropmark_enabled(crop);
            }
            divider(ui);
            let mut clip = app.tools.settings.clipmark;
            if setting_row(ui, Some(glyph::CLIPBOARD), "Clipmark", Some("Clipboard history"), |ui| switch(ui, &mut clip, accent())) {
                app.tools.set_clipmark_enabled(clip);
            }
            divider(ui);
            let mut typ = app.tools.settings.typemark;
            if setting_row(ui, Some(glyph::FONT), "Typemark", Some("Text replacement: abbreviations become text as you type"), |ui| switch(ui, &mut typ, accent())) {
                app.tools.set_typemark_enabled(typ);
            }
            divider(ui);
            let mut rec = app.tools.settings.screenmark;
            if setting_row(ui, Some(glyph::VIDEO), "Screenmark", Some("Screen recording"), |ui| switch(ui, &mut rec, accent())) {
                app.tools.set_screenmark_enabled(rec);
            }
        });
        note(ui, "A tool that's off has no shortcuts or menu items: Clipmark stops keeping what you copy, and Typemark stops watching what you type. Settings, history and snippets are kept.");
        self.panel(ui, app);
        let proxy = self.proxy.clone();
        self.transfer.show(ui, app, proxy.as_ref());
        self.problem_line(ui);
    }

    /// What Drawer's panel does with what's typed in it.
    fn panel(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        section(ui, "Drawer's panel");
        card(ui, |ui| {
            let web = &mut app.tools.settings.web_search;
            setting_row(ui, Some(glyph::GLOBE), "Search the web with", Some("In your browser, when you choose it"), |ui| {
                egui::ComboBox::from_id_salt("web-search").selected_text(web.title()).width(150.0).show_ui(ui, |ui| {
                    for choice in WebSearch::ALL {
                        ui.selectable_value(web, choice, choice.title());
                    }
                });
            });
            divider(ui);
            let tools = &mut *app.tools;
            let about = if tools.settings.panel_files && tools.panel.files.is_off() {
                "Windows' search index is off, so only files you opened lately are found. Turn on the Windows Search service for the rest."
            } else {
                "By name, where Windows' own search looks. Not what programs keep for themselves."
            };
            setting_row(ui, Some(glyph::FOLDER), "Find files and folders", Some(about), |ui| switch(ui, &mut tools.settings.panel_files, accent()));
            divider(ui);
            let on = tools.settings.typemark;
            let about = if on { "Enter puts one in the app you're in, as Find a snippet does." } else { "Typemark is off. Turn it on above first." };
            tool_switch(ui, glyph::FONT, "Find snippets", about, on, &mut tools.settings.panel_snippets);
            divider(ui);
            let on = tools.settings.clipmark;
            let about = match (on, tools.clipmark.settings().hide_from_capture) {
                (false, _) => "Clipmark is off. Turn it on above first.",
                (_, true) => "Enter pastes one from the clipboard history. The panel then stays out of screenshots and screen sharing, as Clipmark's history does.",
                (_, false) => "Enter pastes one from the clipboard history. People watching your screen can see them: Clipmark isn't set to hide its history.",
            };
            tool_switch(ui, glyph::HISTORY, "Find clips", about, on, &mut tools.settings.panel_clips);
            divider(ui);
            let used = &mut app.tools.panel.used;
            let about = "What you open most from the panel comes first in it. That's kept on this PC only, and never what you typed.";
            if setting_row(ui, Some(glyph::HISTORY), "Forget what I've used", Some(about), |ui| ui.add_enabled_ui(!used.is_empty(), |ui| button(ui, None, "Forget")).inner.clicked()) {
                used.forget();
            }
        });
        let keys = app.tools.settings.open_shortcut.map_or("Choose Open Drawer in the tray menu".into(), |s| format!("Press {}", s.display()));
        note(ui, &format!("{keys} to open apps and files, work out sums, search the web, and start everything Drawer does. Nothing you type there is sent anywhere until you choose the web."));
    }

    fn appearance(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        let settings = &mut app.tools.settings;
        page_title(ui, "Appearance");
        section(ui, "Theme");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let width = ((ui.available_width() - 24.0) / 3.0).floor();
            for (choice, title) in [(ThemeChoice::System, "Use Windows' setting"), (ThemeChoice::Light, "Light"), (ThemeChoice::Dark, "Dark")] {
                if theme_card(ui, choice, title, settings.theme == choice, width) {
                    settings.theme = choice;
                }
            }
        });
        ui.add_space(6.0);
        section(ui, "Accent color");
        card(ui, |ui| {
            setting_row(ui, Some(glyph::COLOR), "One color for every tool", Some("Switches, selections and the shortcut being recorded"), |_| {});
            ui.horizontal_wrapped(|ui| {
                ui.add_space(30.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for choice in AccentChoice::ALL {
                    if swatch(ui, choice, settings.accent == choice) {
                        settings.accent = choice;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add_space(30.0);
                note(ui, settings.accent.title());
            });
            ui.add_space(8.0);
        });
        card(ui, |ui| {
            setting_row(ui, Some(glyph::VIEW), "Preview", Some("How the accent looks on controls"), |ui| {
                let mut on = true;
                switch(ui, &mut on, accent());
                ui.add_space(4.0);
                accent_button(ui, None, "Copy");
                ui.add_space(4.0);
                let text = RichText::new("Selected row").size(13.0).color(palette(ui).text);
                ui.add(egui::Button::new(text).fill(selected_fill(ui)).stroke(Stroke::NONE).corner_radius(4));
            });
        });
        note(ui, "Annotation colors in Cropmark's editor don't change.");
    }

    fn capture(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        page_title(ui, "Cropmark");
        let settings = app.tools.cropmark.settings_mut();
        section(ui, "After capturing");
        card(ui, |ui| {
            ui.add_space(4.0);
            for option in AfterCapture::ALL {
                if radio_row(ui, option.title(), settings.after_capture == option, accent()) {
                    settings.after_capture = option;
                }
            }
            ui.add_space(4.0);
        });
        note(ui, "Applies to area, full-screen, last-area and scrolling captures. Copy Text always copies text.");
        section(ui, "Options");
        card(ui, |ui| {
            setting_row(ui, Some(glyph::SOUND), "Play shutter sound", None, |ui| switch(ui, &mut settings.play_sound, accent()));
            divider(ui);
            setting_row(ui, Some(glyph::EDIT), "Close the editor after copying", None, |ui| switch(ui, &mut settings.close_editor_after_copy, accent()));
            divider(ui);
            setting_row(ui, Some(glyph::CROP), "Default tool", Some("The tool the editor starts with"), |ui| {
                egui::ComboBox::from_id_salt("default-tool").selected_text(settings.default_tool.title()).width(150.0).show_ui(ui, |ui| {
                    for tool in Tool::STARTING {
                        ui.selectable_value(&mut settings.default_tool, tool, tool.title());
                    }
                });
            });
        });
        section(ui, "Split Rows");
        card(ui, |ui| {
            setting_row(
                ui,
                Some(glyph::CLIPBOARD),
                "Keep rows together as a collection",
                Some("On: the rows stay in table order and can be pasted in order. Off: each row goes into Clipmark's history as an ordinary clip."),
                |ui| switch(ui, &mut settings.rows_into_collection, accent()),
            );
        });
        section(ui, "Save folder");
        let path = settings.save_folder.display().to_string();
        let choosing = self.choosing_folder;
        let choose = card(ui, |ui| {
            setting_row(ui, Some(glyph::FOLDER), &path, Some("Saved screenshots go here; Save… in the editor starts here"), |ui| {
                ui.add_enabled_ui(!choosing, |ui| button(ui, None, "Choose…")).inner.clicked()
            })
        });
        if choose {
            self.choose_folder(app);
        }
    }

    fn clipboard(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        page_title(ui, "Clipmark");
        let clipmark = &mut app.tools.clipmark;
        card(ui, |ui| {
            let mut keep = !clipmark.settings().paused;
            if setting_row(ui, Some(glyph::HISTORY), "Keep clipboard history", Some("Off pauses it: nothing new is kept"), |ui| switch(ui, &mut keep, accent())) {
                clipmark.settings_mut().paused = !keep;
            }
            divider(ui);
            let hide = &mut clipmark.settings_mut().hide_from_capture;
            setting_row(
                ui,
                Some(glyph::HIDE),
                "Hide from screenshots and screen sharing",
                Some("Others see a blank area where the history is (Teams, Zoom, recordings). You still see it."),
                |ui| switch(ui, hide, accent()),
            );
            divider(ui);
            let fuzzy = &mut clipmark.settings_mut().fuzzy_search;
            setting_row(
                ui,
                Some(glyph::SEARCH),
                "Fuzzy search",
                Some("Letters in order match too: gcm finds \"git commit -m\". Off finds only words as typed, which suits IDs, hashes and amounts."),
                |ui| switch(ui, fuzzy, accent()),
            );
        });
        section(ui, "Text actions");
        card(ui, |ui| {
            let keys = clipmark.settings().actions_shortcut.map(|s| s.display());
            let what = match &keys {
                Some(keys) => format!("Select text in any app and press {keys} to change it, tidy it, add it up or find it in your clips."),
                None => "Give it a shortcut in Settings › Shortcuts to use it.".to_string(),
            };
            let on = &mut clipmark.settings_mut().text_actions;
            setting_row(ui, Some(glyph::EDIT), "Text actions", Some(&what), |ui| switch(ui, on, accent()));
        });
        note(ui, "Its shortcut, and shortcuts for single actions, are in Settings › Shortcuts. Drawer copies the selection to read it, then puts back what was on the clipboard. Text you only select never joins the history.");
        section(ui, "History");
        let unpinned = clipmark.unpinned_clips();
        let mut clear = false;
        card(ui, |ui| {
            setting_row(ui, Some(glyph::CLIPBOARD), "Clips to keep", Some("Older clips are deleted. Pinned clips are always kept."), |ui| {
                let max = &mut clipmark.settings_mut().max_clips;
                egui::ComboBox::from_id_salt("max-clips").selected_text(max.to_string()).width(96.0).show_ui(ui, |ui| {
                    for n in MAX_CLIPS_CHOICES {
                        ui.selectable_value(max, n, n.to_string());
                    }
                });
            });
            divider(ui);
            let what = match unpinned {
                0 => "Nothing to clear".to_string(),
                1 => "1 clip, not counting pinned ones".to_string(),
                n => format!("{n} clips, not counting pinned ones"),
            };
            setting_row(ui, Some(glyph::DELETE), "Clear history", Some(&what), |ui| {
                if self.confirm_clear {
                    let danger = egui::Button::new(RichText::new("Clear").color(Color32::WHITE)).fill(Color32::from_rgb(0xC4, 0x2B, 0x1C)).min_size(vec2(0.0, 32.0));
                    if ui.add(danger).clicked() {
                        clear = true;
                    }
                    if button(ui, None, "Cancel").clicked() {
                        self.confirm_clear = false;
                    }
                } else if ui.add_enabled_ui(unpinned > 0, |ui| button(ui, None, "Clear…")).inner.clicked() {
                    self.confirm_clear = true;
                }
            });
        });
        if clear {
            clipmark.clear_history();
            self.confirm_clear = false;
        }
        section(ui, "Table rows from Cropmark");
        card(ui, |ui| {
            ui.add_space(4.0);
            for option in clipmark::settings::RowsAs::ALL {
                if radio_row(ui, option.title(), clipmark.settings().rows_as == option, accent()) {
                    clipmark.settings_mut().rows_as = option;
                }
            }
            ui.add_space(4.0);
        });
        note(ui, "Pasting a row puts this on the clipboard. Shift+Enter always pastes its text. A row's text is what Cropmark read in it, so a search finds it either way.");
        let collections = clipmark.collections().to_vec();
        if !collections.is_empty() {
            let mut delete = None;
            section(ui, "Collections");
            card(ui, |ui| {
                for (i, c) in collections.iter().enumerate() {
                    if i > 0 {
                        divider(ui);
                    }
                    let what = format!("{} row{}, {}", c.rows, if c.rows == 1 { "" } else { "s" }, clipmark::model::age(clipmark::model::now_ms(), c.created));
                    setting_row(ui, Some(glyph::CLIPBOARD), &c.name, Some(&what), |ui| {
                        if self.confirm_delete == Some(c.id) {
                            let danger = egui::Button::new(RichText::new("Delete").color(Color32::WHITE)).fill(Color32::from_rgb(0xC4, 0x2B, 0x1C)).min_size(vec2(0.0, 32.0));
                            if ui.add(danger).clicked() {
                                delete = Some(c.id);
                            }
                            if button(ui, None, "Cancel").clicked() {
                                self.confirm_delete = None;
                            }
                        } else if button(ui, None, "Delete…").clicked() {
                            self.confirm_delete = Some(c.id);
                        }
                    });
                }
            });
            if let Some(id) = delete {
                clipmark.delete_collection(id);
                self.confirm_delete = None;
            }
        }
        section(ui, "Don't keep copies from these apps");
        let text = self.ignored_apps.get_or_insert_with(|| clipmark.settings().ignored_apps_text());
        card(ui, |ui| {
            ui.add_space(8.0);
            let edit = egui::TextEdit::multiline(text).desired_rows(4).desired_width(f32::INFINITY).frame(egui::Frame::NONE);
            if ui.add(edit).changed() {
                clipmark.settings_mut().set_ignored_apps_text(text);
            }
            ui.add_space(8.0);
        });
        note(ui, "One app per line, by its file name (KeePassXC.exe). Password managers mark most copies as private, and those are never kept; this catches the ones that don't.");
    }

    fn snippets(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        page_title(ui, "Typemark");
        let typemark = &mut app.tools.typemark;
        let library = typemark.library();
        let (snippets, groups) = (library.all().count(), library.groups.len());
        card(ui, |ui| {
            let mut on = !typemark.settings().paused;
            let status = typemark.status();
            if setting_row(ui, Some(glyph::FONT), "Expand snippets", Some(&status), |ui| switch(ui, &mut on, accent())) {
                typemark.settings_mut().paused = !on;
            }
            divider(ui);
            let what = format!("{snippets} snippet{} in {groups} group{}", if snippets == 1 { "" } else { "s" }, if groups == 1 { "" } else { "s" });
            setting_row(ui, Some(glyph::EDIT), "Snippets", Some(&what), |ui| {
                if button(ui, None, "Edit snippets…").clicked() {
                    typemark.push(typemark::events::TypeEvent::OpenSnippets);
                }
            });
            divider(ui);
            let search = match typemark.settings().search_shortcut {
                Some(s) => format!("Press {} to find a snippet by its name or text, and put it in", s.display()),
                None => "Set a shortcut in Shortcuts to find a snippet by its name or text, and put it in".to_string(),
            };
            setting_row(ui, Some(glyph::SEARCH), "Search snippets", Some(&search), |_| {});
            divider(ui);
            let mut suggest = typemark.settings().suggest;
            let about = "Notices sentences of three words or more that you type again and again, and offers them in the Snippets window. Kept in memory only, never written down, and never in the apps below";
            if setting_row(ui, Some(glyph::ADD), "Suggest snippets", Some(about), |ui| switch(ui, &mut suggest, accent())) {
                typemark.settings_mut().suggest = suggest;
            }
        });
        section(ui, "When a snippet expands");
        card(ui, |ui| {
            ui.add_space(4.0);
            for option in typemark::settings::Expand::ALL {
                if radio_row(ui, option.title(), typemark.settings().expand == option, accent()) {
                    typemark.settings_mut().expand = option;
                }
            }
            ui.add_space(4.0);
        });
        note(ui, "After a space is safer: an abbreviation that's also a word, or the start of one, expands only once it's finished. The space or punctuation you typed stays. A snippet can choose its own in the Snippets window.");
        section(ui, "Don't expand in these apps");
        let text = self.excluded_apps.get_or_insert_with(|| typemark.settings().excluded_apps_text());
        card(ui, |ui| {
            ui.add_space(8.0);
            let edit = egui::TextEdit::multiline(text).desired_rows(4).desired_width(f32::INFINITY).frame(egui::Frame::NONE);
            if ui.add(edit).changed() {
                typemark.settings_mut().set_excluded_apps_text(text);
            }
            ui.add_space(8.0);
        });
        note(ui, "One app per line, by its file name (Game.exe). Snippets never expand in password fields, and can't in apps running as administrator: Windows keeps other apps from typing into them.");
    }

    fn recordings(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        use screenmark::settings::{COUNTDOWN_CHOICES, FPS_CHOICES};
        page_title(ui, "Screenmark");
        let settings = app.tools.screenmark.settings_mut();
        section(ui, "What to record");
        card(ui, |ui| {
            setting_row(ui, Some(glyph::SOUND), "Computer sound", Some("What you hear: videos, calls, alerts"), |ui| switch(ui, &mut settings.computer_sound, accent()));
            divider(ui);
            setting_row(ui, Some(glyph::MICROPHONE), "Microphone", Some("Your voice, from the microphone Windows uses"), |ui| switch(ui, &mut settings.microphone, accent()));
            divider(ui);
            setting_row(ui, Some(glyph::CAMERA), "Camera", Some("You, in a round picture on the screen that you can drag and resize"), |ui| switch(ui, &mut settings.camera, accent()));
            divider(ui);
            setting_row(ui, Some(glyph::POINTER), "Mouse pointer", None, |ui| switch(ui, &mut settings.cursor, accent()));
        });
        note(ui, "The bar shown before each recording has these switches too.");
        section(ui, "For whoever watches");
        card(ui, |ui| {
            setting_row(ui, Some(glyph::POINTER), "Rings around clicks", None, |ui| switch(ui, &mut settings.clicks, accent()));
            divider(ui);
            setting_row(ui, Some(glyph::KEYBOARD), "Shortcuts you press", Some("Like Ctrl C. What you type is never shown or kept"), |ui| switch(ui, &mut settings.keys, accent()));
            divider(ui);
            setting_row(ui, Some(glyph::SEARCH), "Zoom and polish afterwards", Some("Opens the editor when you stop. It zooms in on clicks and draws the pointer"), |ui| switch(ui, &mut settings.polish, accent()));
        });
        section(ui, "Video");
        card(ui, |ui| {
            setting_row(ui, Some(glyph::VIDEO), "Frames per second", Some("60 is smoother; 30 makes smaller files"), |ui| {
                egui::ComboBox::from_id_salt("fps").selected_text(settings.fps.to_string()).width(110.0).show_ui(ui, |ui| {
                    for fps in FPS_CHOICES {
                        ui.selectable_value(&mut settings.fps, fps, fps.to_string());
                    }
                });
            });
            divider(ui);
            let seconds = |s: u32| if s == 0 { "Off".to_string() } else { format!("{s} seconds") };
            setting_row(ui, Some(glyph::TIMER), "Countdown", Some("Time to get ready before it starts"), |ui| {
                egui::ComboBox::from_id_salt("countdown").selected_text(seconds(settings.countdown)).width(110.0).show_ui(ui, |ui| {
                    for s in COUNTDOWN_CHOICES {
                        ui.selectable_value(&mut settings.countdown, s, seconds(s));
                    }
                });
            });
        });
        section(ui, "Save folder");
        let path = settings.save_folder.display().to_string();
        let choosing = self.choosing_folder;
        let choose = card(ui, |ui| {
            setting_row(ui, Some(glyph::FOLDER), &path, Some("Recordings are saved here"), |ui| {
                ui.add_enabled_ui(!choosing, |ui| button(ui, None, "Choose…")).inner.clicked()
            })
        });
        if choose {
            self.choose_folder(app);
        }
    }

    fn shortcuts(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        page_title(ui, "Shortcuts");
        let mut clicked: Option<Row> = None;
        let mut show_print_screen_button = false;
        let (crop_on, clip_on) = (app.tools.settings.cropmark, app.tools.settings.clipmark);
        let mut restart_explorer = false;
        section(ui, "Drawer");
        card(ui, |ui| {
            let warning = app.tools.open_key.is_taken().then_some("Another app or Windows already uses this shortcut.");
            if self.shortcut_row(ui, Row::Open, "Open Drawer, to find anything", app.tools.settings.open_shortcut, warning) {
                clicked = Some(Row::Open);
            }
            divider(ui);
            let mut win_s = app.tools.settings.win_s;
            let taken = win_s && app.tools.open_key.win_s_is_taken();
            let description = if taken {
                "Windows still has Win+S. It lets go when File Explorer restarts, or after you sign in again."
            } else if win_s {
                "Windows' own search no longer opens with Win+S"
            } else if self.win_s_turned_off {
                "Windows gets Win+S back when File Explorer restarts, or after you sign in again"
            } else {
                "Instead of Windows' own search"
            };
            if setting_row(ui, None, "Win+S opens it too", Some(description), |ui| switch(ui, &mut win_s, accent())) {
                match app.tools.set_win_s(win_s) {
                    Ok(()) => self.win_s_turned_off = !win_s,
                    Err(e) => self.problem = Some(format!("Couldn't change Win+S: {e}")),
                }
            }
            if taken {
                divider(ui);
                restart_explorer |= restart_row(ui, "Win+S");
            }
        });
        if crop_on {
            section(ui, "Cropmark");
            card(ui, |ui| {
                for (i, c) in Command::ALL.into_iter().enumerate() {
                    if i > 0 {
                        divider(ui);
                    }
                    let shortcut = app.tools.cropmark.settings().shortcut(c);
                    let taken = app.tools.cropmark.unavailable().contains(&c);
                    let warning = shortcut_warning(shortcut, taken, self.print_screen_setting);
                    show_print_screen_button |= warning == Some(PRINT_SCREEN_WARNING);
                    if self.shortcut_row(ui, Row::Cropmark(c), c.title(), shortcut, warning) {
                        clicked = Some(Row::Cropmark(c));
                    }
                }
            });
        }
        if clip_on {
            section(ui, "Clipmark");
            card(ui, |ui| {
                let clipmark = &app.tools.clipmark;
                let shortcut = clipmark.settings().shortcut;
                let warning = clipmark.is_taken(ClipKey::History).then_some("Another app or Windows already uses this shortcut.");
                if self.shortcut_row(ui, Row::Clipmark, "Show clipboard history", shortcut, warning) {
                    clicked = Some(Row::Clipmark);
                }
                divider(ui);
                let mut win_v = clipmark.settings().win_v;
                let taken = win_v && clipmark.is_taken(ClipKey::WinV);
                let description = if taken {
                    "Windows still has Win+V. It lets go when File Explorer restarts, or after you sign in again."
                } else if win_v {
                    "Windows' own clipboard history no longer opens with Win+V"
                } else if self.win_v_turned_off {
                    "Windows gets Win+V back when File Explorer restarts, or after you sign in again"
                } else {
                    "Instead of Windows' own clipboard history"
                };
                if setting_row(ui, None, "Win+V opens it too", Some(description), |ui| switch(ui, &mut win_v, accent())) {
                    match app.tools.clipmark.set_win_v(win_v) {
                        Ok(()) => self.win_v_turned_off = !win_v,
                        Err(e) => self.problem = Some(format!("Couldn't change Win+V: {e}")),
                    }
                }
                if taken {
                    divider(ui);
                    restart_explorer |= restart_row(ui, "Win+V");
                }
                let clipmark = &app.tools.clipmark;
                if clipmark.settings().text_actions {
                    divider(ui);
                    let warning = clipmark.is_taken(ClipKey::Actions).then_some("Another app or Windows already uses this shortcut.");
                    if self.shortcut_row(ui, Row::TextActions, "Text actions on what's selected", clipmark.settings().actions_shortcut, warning) {
                        clicked = Some(Row::TextActions);
                    }
                    divider(ui);
                    let taken = |a: Action| clipmark.is_taken(ClipKey::Run(a));
                    let what = match clipmark.settings().action_shortcuts.len() {
                        _ if Action::ALL.into_iter().any(taken) => "Another app or Windows already uses one of these shortcuts.".to_string(),
                        0 => "Give an action its own shortcut to run it straight away, without the list".to_string(),
                        1 => "1 action has its own shortcut, which runs it straight away".to_string(),
                        n => format!("{n} actions have their own shortcuts, which run them straight away"),
                    };
                    let open = self.show_actions;
                    if setting_row(ui, None, "Shortcuts for single text actions", Some(&what), |ui| button(ui, None, if open { "Hide" } else { "Show" }).clicked()) {
                        self.show_actions = !open;
                    }
                    for action in Action::ALL.into_iter().filter(|_| open) {
                        divider(ui);
                        let shortcut = clipmark.settings().action_shortcuts.get(&action).copied();
                        let warning = taken(action).then_some("Another app or Windows already uses this shortcut.");
                        if self.shortcut_row(ui, Row::Action(action), action.title(), shortcut, warning) {
                            clicked = Some(Row::Action(action));
                        }
                    }
                }
            });
        }
        if app.tools.settings.typemark {
            section(ui, "Typemark");
            card(ui, |ui| {
                let typemark = &app.tools.typemark;
                let warning = typemark.is_taken(typemark::app::TypeKey::Pause).then_some("Another app or Windows already uses this shortcut.");
                if self.shortcut_row(ui, Row::Typemark, "Pause or resume snippets", typemark.settings().pause_shortcut, warning) {
                    clicked = Some(Row::Typemark);
                }
                divider(ui);
                let warning = typemark.is_taken(typemark::app::TypeKey::Search).then_some("Another app or Windows already uses this shortcut.");
                if self.shortcut_row(ui, Row::TypemarkSearch, "Search snippets", typemark.settings().search_shortcut, warning) {
                    clicked = Some(Row::TypemarkSearch);
                }
            });
        }
        if app.tools.settings.screenmark {
            section(ui, "Screenmark");
            card(ui, |ui| {
                for (i, key) in RecKey::ALL.into_iter().enumerate() {
                    if i > 0 {
                        divider(ui);
                    }
                    let title = match key {
                        RecKey::Area => "Record an area or window, or stop",
                        RecKey::Screen => "Record the full screen, or stop",
                        RecKey::Pause => "Pause or resume a recording",
                    };
                    let shortcut = *recording_shortcut(app.tools.screenmark.settings_mut(), key);
                    let warning = app.tools.screenmark.is_taken(key).then_some("Another app or Windows already uses this shortcut.");
                    if self.shortcut_row(ui, Row::Screenmark(key), title, shortcut, warning) {
                        clicked = Some(Row::Screenmark(key));
                    }
                }
            });
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button(ui, None, "Restore defaults").clicked() {
                self.stop_recording(app);
                restore_default_shortcuts(app.tools);
            }
            if show_print_screen_button && button(ui, None, "Open keyboard settings").clicked() {
                open_keyboard_settings();
            }
            ui.add_space(6.0);
            note(ui, "Click a shortcut, then press the new keys. Delete removes it.");
        });
        self.problem_line(ui);
        if restart_explorer {
            app.events.push(ShellEvent::RestartExplorer);
        }
        if let Some(row) = clicked {
            if self.recorder.is_recording(row) {
                self.stop_recording(app);
            } else {
                self.start_recording(row, app);
            }
        }
    }

    /// One shortcut: its title (and any warning) on the left, its keys on the right, which
    /// record new ones when clicked. True when they were clicked.
    fn shortcut_row(&self, ui: &mut Ui, row: Row, title: &str, shortcut: Option<Shortcut>, warning: Option<&str>) -> bool {
        let recording = self.recorder.is_recording(row);
        let description = if recording { Some("Press the new keys. Esc keeps the old one, Delete removes it.") } else { warning };
        let display = shortcut.map(|s| s.display());
        let warn = warning.is_some() && !recording;
        setting_row(ui, None, title, description, |ui| shortcut_keys(ui, display.as_deref(), recording, warn).clicked())
    }

    /// Settings › About: what's known about new versions, and the daily look.
    fn updates(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        use crate::updates::State;
        let updates = &app.tools.updates;
        if !updates.on {
            note(ui, "This copy was built from source, so it doesn't update itself.");
            return;
        }
        let version = updates.available.as_ref().map(|o| o.update.version.clone());
        let title = match (&updates.state, &version) {
            (State::Checking, _) => "Looking for a new version…".to_string(),
            (State::Downloading(p), Some(v)) => format!("Downloading Drawer {v}… {:.0}%", p * 100.0),
            (State::Installing, Some(v)) => format!("Installing Drawer {v}…"),
            (_, Some(v)) => format!("Drawer {v} is available"),
            (State::Newest, None) => "You have the newest version".to_string(),
            _ => "Updates".to_string(),
        };
        let asks = if updates.asks { " Windows asks for an administrator's approval." } else { "" };
        let description = version.as_ref().map(|_| format!("Drawer closes and opens again. A recording that's running is saved first.{asks}"));
        let (busy, failed) = (updates.busy(), if let State::Failed(why) = &updates.state { Some(why.clone()) } else { None });
        let page = updates.available.as_ref().map(|o| o.page());
        section(ui, "Updates");
        card(ui, |ui| {
            let glyph = if version.is_some() { glyph::DOWNLOAD } else { glyph::SYNC };
            setting_row(ui, Some(glyph), &title, description.as_deref(), |ui| {
                if busy {
                    return;
                }
                // From the right.
                match &page {
                    Some(page) => {
                        if accent_button(ui, None, "Update").clicked() {
                            app.events.push(ShellEvent::InstallUpdate);
                        }
                        if button(ui, None, "What's New").clicked() {
                            let _ = drawer_win::access::start(std::path::Path::new(page), "");
                        }
                    }
                    None => {
                        if button(ui, None, "Check Now").clicked() {
                            app.events.push(ShellEvent::CheckForUpdates);
                        }
                    }
                }
            });
            divider(ui);
            let mut daily = app.tools.settings.daily_updates == Some(true);
            let changed = setting_row(ui, Some(glyph::HISTORY), "Look for a new version once a day", Some("Asks GitHub for the newest version and sends nothing about you"), |ui| switch(ui, &mut daily, accent()));
            if changed {
                app.tools.settings.daily_updates = Some(daily);
            }
        });
        if let Some(why) = failed {
            ui.label(RichText::new(why).size(12.0).color(palette(ui).warning));
        }
    }

    fn about(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        page_title(ui, "About");
        let ppp = ui.ctx().pixels_per_point();
        let size_px = (80.0 * ppp).round() as u32;
        if self.icon.as_ref().is_none_or(|(s, _)| *s != size_px) {
            let image = egui::ColorImage::from_rgba_unmultiplied([size_px as usize, size_px as usize], &crate::icon::app_rgba(size_px));
            let tex = ui.ctx().load_texture("about-icon", image, egui::TextureOptions::LINEAR);
            self.icon = Some((size_px, tex));
        }
        card(ui, |ui| {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if let Some((_, tex)) = &self.icon {
                    ui.image((tex.id(), vec2(80.0, 80.0)));
                }
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.add_space(10.0);
                    ui.label(semibold("Drawer", 24.0).color(palette(ui).text));
                    note(ui, &format!("Version {}", env!("CARGO_PKG_VERSION")));
                });
            });
            ui.add_space(12.0);
        });
        self.updates(ui, app);
        card(ui, |ui| {
            setting_row(ui, Some(glyph::CROP), "Cropmark", Some("Screenshots and markup"), |_| {});
            divider(ui);
            setting_row(ui, Some(glyph::CLIPBOARD), "Clipmark", Some("Clipboard history"), |_| {});
            divider(ui);
            setting_row(ui, Some(glyph::FONT), "Typemark", Some("Text replacement"), |_| {});
            divider(ui);
            setting_row(ui, Some(glyph::VIDEO), "Screenmark", Some("Screen recording"), |_| {});
        });
    }
}

impl UiWindow<DrawerUi> for SettingsWindow {
    fn ui(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        self.visible_page(app);
        self.stop_recording_out_of_sight(app);
        let p = palette(ui);
        egui::Panel::left("settings nav")
            .exact_size(232.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(p.window).inner_margin(egui::Margin { left: 12, right: 8, top: 8, bottom: 8 }))
            .show(ui, |ui| self.sidebar(ui, app));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.window).inner_margin(egui::Margin { left: 16, right: 8, top: 4, bottom: 0 })).show(ui, |ui| {
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(y) = self.scroll_to.take() {
                area = area.vertical_scroll_offset(y);
            }
            area.show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 24.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                match self.page {
                    Page::General => self.general(ui, app),
                    Page::Appearance => self.appearance(ui, app),
                    Page::Cropmark => self.capture(ui, app),
                    Page::Clipmark => self.clipboard(ui, app),
                    Page::Typemark => self.snippets(ui, app),
                    Page::Screenmark => self.recordings(ui, app),
                    Page::Shortcuts => self.shortcuts(ui, app),
                    Page::Sync => self.sync.show(ui, app),
                    Page::About => self.about(ui, app),
                }
                ui.add_space(24.0);
            });
        });
    }

    fn raw_event(&mut self, event: &WindowEvent, app: &mut DrawerCtx) -> bool {
        match event {
            WindowEvent::Focused(false) => {
                self.stop_recording(app);
                return false;
            }
            WindowEvent::Focused(true) => {
                self.print_screen_setting = cropmark::app::registry::print_screen_setting();
                app.tools.retry_win_keys();
                return false;
            }
            _ => {}
        }
        match self.recorder.event(event) {
            Recorded::Pass => false,
            Recorded::Consumed => true,
            Recorded::Done(row, result) => {
                app.tools.pause_shortcuts(false);
                match result {
                    RecorderResult::Keep | RecorderResult::Reject => {}
                    RecorderResult::Remove => assign_shortcut(app.tools, row, None),
                    RecorderResult::Set(s) => assign_shortcut(app.tools, row, Some(s)),
                }
                true
            }
        }
    }

    fn close_requested(&mut self, app: &mut DrawerCtx) -> bool {
        self.stop_recording(app);
        true
    }

    fn gpu_reset(&mut self) {
        self.icon = None;
    }
}

/// "Work over administrator apps", for Settings and the welcome window. True when Turn On… was
/// clicked: push `ShellEvent::SetUpAccess`.
pub fn permission_card(ui: &mut Ui, allowed: bool, busy: bool) -> bool {
    let mut turn_on = false;
    card(ui, |ui| {
        setting_row(
            ui,
            Some(glyph::SHIELD),
            "Work over administrator apps",
            Some("Capture, paste and expand snippets while an app running as administrator, such as Task Manager, is in front"),
            |ui| {
                if allowed {
                    let p = palette(ui);
                    ui.label(RichText::new("Allowed").size(14.0).color(p.text_secondary));
                    ui.label(RichText::new(glyph::CHECK.to_string()).font(drawer_shell::widgets::icon_font(14.0)).color(accent()));
                } else if busy {
                    ui.label(RichText::new("Waiting for Windows…").size(14.0).color(palette(ui).text_secondary));
                } else {
                    turn_on = button(ui, None, "Turn On…").clicked();
                }
            },
        );
    });
    turn_on
}

/// One accent color to choose: a filled circle, ringed when chosen. Windows' accent has a
/// small Windows-logo-like square in it. True when clicked.
fn swatch(ui: &mut Ui, choice: AccentChoice, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::click());
    let center = rect.center();
    let color = choice.color();
    let p = ui.painter();
    p.circle_filled(center, 11.0, color);
    if selected {
        p.circle_stroke(center, 14.0, Stroke::new(2.0, palette(ui).text));
    }
    if choice == AccentChoice::Windows {
        let s = 3.2;
        for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let c = center + vec2(dx * (s / 2.0 + 0.6), dy * (s / 2.0 + 0.6));
            p.rect_filled(egui::Rect::from_center_size(c, vec2(s, s)), 0.0, Color32::WHITE);
        }
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.on_hover_text(choice.title()).clicked()
}

/// A theme to choose: a small picture of a window in it, and a radio button with its name.
/// True when clicked.
fn theme_card(ui: &mut Ui, choice: ThemeChoice, title: &str, selected: bool, width: f32) -> bool {
    use drawer_shell::style::{DARK, LIGHT, Palette};
    let p = palette(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 136.0), Sense::click());
    let painter = ui.painter();
    let fill = if response.hovered() { p.control_hover } else { p.card };
    painter.rect(rect, 8.0, fill, Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    if selected {
        painter.rect_stroke(rect, 8.0, Stroke::new(2.0, accent()), StrokeKind::Inside);
    }
    let preview = egui::Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(width - 16.0, 88.0));
    let mini = |area: egui::Rect, corners: egui::CornerRadius, pal: &Palette| {
        painter.rect_filled(area, corners, pal.window);
        let inner = area.shrink(10.0);
        painter.rect_filled(egui::Rect::from_min_size(inner.min, vec2(inner.width() * 0.5, 8.0)), 4.0, pal.text_disabled);
        for i in 0..2 {
            let row = egui::Rect::from_min_size(inner.min + vec2(0.0, 16.0 + i as f32 * 24.0), vec2(inner.width(), 18.0));
            painter.rect(row, 4.0, pal.card, Stroke::new(1.0, pal.card_border), StrokeKind::Inside);
        }
    };
    match choice {
        ThemeChoice::Light => mini(preview, egui::CornerRadius::same(6), &LIGHT),
        ThemeChoice::Dark => mini(preview, egui::CornerRadius::same(6), &DARK),
        ThemeChoice::System => {
            let (left, right) = preview.split_left_right_at_fraction(0.5);
            mini(left, egui::CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 }, &LIGHT);
            mini(right, egui::CornerRadius { nw: 0, sw: 0, ne: 6, se: 6 }, &DARK);
        }
    }
    painter.rect_stroke(preview, 6.0, Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    radio_mark(ui, egui::pos2(rect.left() + 20.0, rect.bottom() - 20.0), selected, accent());
    ui.painter().text(egui::pos2(rect.left() + 38.0, rect.bottom() - 20.0), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(14.0), p.text);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}
/// A switch for something a tool has to be on for.
fn tool_switch(ui: &mut Ui, glyph: char, title: &str, about: &str, tool_is_on: bool, on: &mut bool) {
    setting_row(ui, Some(glyph), title, Some(about), |ui| {
        ui.add_enabled_ui(tool_is_on, |ui| {
            // Shown off with its tool, but kept for when that's on again.
            let mut shown = *on && tool_is_on;
            if switch(ui, &mut shown, accent()) {
                *on = shown;
            }
        });
    });
}

/// Offers to restart File Explorer, which then lets go of `keys`. Whether it was clicked.
fn restart_row(ui: &mut Ui, keys: &str) -> bool {
    let about = format!("So Windows lets go of {keys} now. Its open windows close.");
    setting_row(ui, Some(glyph::WARNING), "Restart File Explorer", Some(&about), |ui| button(ui, None, "Restart").clicked())
}

fn open_keyboard_settings() {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::w;
    unsafe {
        ShellExecuteW(None, w!("open"), w!("ms-settings:easeofaccess-keyboard"), None, None, SW_SHOWNORMAL);
    }
}

/// The settings window's HWND as a dialog parent, for rfd on a worker thread.
pub(crate) struct Parent(pub(crate) isize);

impl winit::raw_window_handle::HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<winit::raw_window_handle::WindowHandle<'_>, winit::raw_window_handle::HandleError> {
        use winit::raw_window_handle::{HandleError, RawWindowHandle, Win32WindowHandle, WindowHandle};
        let hwnd = std::num::NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        // SAFETY: nothing is borrowed: rfd copies the raw HWND out at once (`set_parent`), and
        // a window that has since closed only makes Windows show the dialog without an owner.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(hwnd))) })
    }
}

impl winit::raw_window_handle::HasDisplayHandle for Parent {
    fn display_handle(&self) -> Result<winit::raw_window_handle::DisplayHandle<'_>, winit::raw_window_handle::HandleError> {
        Ok(winit::raw_window_handle::DisplayHandle::windows())
    }
}

/// `WIN_V` is what "Win+V opens it too" registers.
const _: Shortcut = WIN_V;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{LoginStore, Tools};

    #[test]
    fn pages_have_titles_and_heights_and_follow_the_tools() {
        for page in Page::ALL {
            assert!(!page.title().is_empty());
            let _ = page.glyph();
        }
        let only = |crop, clip, typ| crate::settings::DrawerSettings { cropmark: crop, clipmark: clip, typemark: typ, ..Default::default() };
        assert!(!Page::Cropmark.shown(&only(false, true, true)) && Page::Cropmark.shown(&only(true, false, false)));
        assert!(!Page::Clipmark.shown(&only(true, false, true)) && Page::Clipmark.shown(&only(false, true, false)));
        assert!(!Page::Typemark.shown(&only(true, true, false)) && Page::Typemark.shown(&only(false, false, true)));
        let without = crate::settings::DrawerSettings { screenmark: false, ..Default::default() };
        assert!(!Page::Screenmark.shown(&without) && Page::Screenmark.shown(&Default::default()));
        assert!(Page::Shortcuts.shown(&only(false, false, false)) && Page::General.shown(&only(false, false, false)));
    }

    /// Tools for tests: the debug settings files, an in-memory history, and a local
    /// "Open at login". Never started, so nothing is registered or watched.
    fn tools() -> Tools {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("window-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        crate::app::harness_tools(Default::default(), &dir)
    }

    #[test]
    fn a_shortcut_moves_between_tools() {
        let mut tools = tools();
        let ctrl_alt_v = DEFAULT_SHORTCUT;
        assign_shortcut(&mut tools, Row::Cropmark(Command::Area), Some(ctrl_alt_v));
        assert_eq!(tools.cropmark.settings().shortcut(Command::Area), Some(ctrl_alt_v));
        assert_eq!(tools.clipmark.settings().shortcut, None, "taken from Clipmark");
        let ctrl_shift_1 = Command::FullScreen.default_shortcut();
        assign_shortcut(&mut tools, Row::Clipmark, Some(ctrl_shift_1));
        assert_eq!(tools.clipmark.settings().shortcut, Some(ctrl_shift_1));
        assert_eq!(tools.cropmark.settings().shortcut(Command::FullScreen), None, "taken from Cropmark");
        assign_shortcut(&mut tools, Row::Clipmark, None);
        assert_eq!(tools.clipmark.settings().shortcut, None);
        assign_shortcut(&mut tools, Row::Clipmark, Some(DEFAULT_ACTIONS_SHORTCUT));
        assert_eq!(tools.clipmark.settings().actions_shortcut, None, "taken from Text actions");
        assign_shortcut(&mut tools, Row::TextActions, Some(DEFAULT_ACTIONS_SHORTCUT));
        assert_eq!((tools.clipmark.settings().shortcut, tools.clipmark.settings().actions_shortcut), (None, Some(DEFAULT_ACTIONS_SHORTCUT)));
        let ctrl_shift_7 = screenmark::settings::DEFAULT_AREA;
        assign_shortcut(&mut tools, Row::Typemark, Some(ctrl_shift_7));
        assert_eq!(tools.screenmark.settings().area_shortcut, None, "taken from Screenmark");
        assign_shortcut(&mut tools, Row::Screenmark(RecKey::Pause), Some(ctrl_shift_7));
        assert_eq!((tools.typemark.settings().pause_shortcut, tools.screenmark.settings().pause_shortcut), (None, Some(ctrl_shift_7)));
        assign_shortcut(&mut tools, Row::Clipmark, Some(DEFAULT_OPEN_SHORTCUT));
        assert_eq!(tools.settings.open_shortcut, None, "taken from Drawer's panel");
        assign_shortcut(&mut tools, Row::Open, Some(DEFAULT_OPEN_SHORTCUT));
        assert_eq!((tools.settings.open_shortcut, tools.clipmark.settings().shortcut), (Some(DEFAULT_OPEN_SHORTCUT), None));
        let _ = LoginStore::Local(false);
    }

    #[test]
    fn a_text_action_can_have_a_shortcut() {
        let mut tools = tools();
        let of = |tools: &Tools, a: Action| tools.clipmark.settings().action_shortcuts.get(&a).copied();
        assert!(tools.clipmark.settings().action_shortcuts.is_empty(), "none at first");
        let free = Shortcut::new(0x55, drawer_win::shortcut::MOD_CONTROL | drawer_win::shortcut::MOD_ALT);
        assign_shortcut(&mut tools, Row::Action(Action::Upper), Some(free));
        assign_shortcut(&mut tools, Row::Action(Action::Search), Some(free));
        assert_eq!((of(&tools, Action::Upper), of(&tools, Action::Search)), (None, Some(free)), "taken from another action");
        assign_shortcut(&mut tools, Row::Action(Action::Lower), Some(DEFAULT_SHORTCUT));
        assert_eq!(tools.clipmark.settings().shortcut, None, "taken from the history");
        restore_default_shortcuts(&mut tools);
        assert_eq!(tools.clipmark.settings().shortcut, Some(DEFAULT_SHORTCUT));
        assert!(tools.clipmark.settings().action_shortcuts.is_empty(), "none is their default");
        assign_shortcut(&mut tools, Row::Action(Action::Search), Some(free));
        assign_shortcut(&mut tools, Row::Action(Action::Search), None);
        assert!(tools.clipmark.settings().action_shortcuts.is_empty(), "removed");
    }

    #[test]
    fn every_row_keeps_its_own_shortcut() {
        let mut tools = tools();
        for (i, row) in Row::all().enumerate() {
            let s = Shortcut::new(0x70 + i as u16, drawer_win::shortcut::MOD_CONTROL);
            assign_shortcut(&mut tools, row, Some(s));
        }
        for (i, row) in Row::all().enumerate() {
            assert_eq!(row.shortcut(&mut tools), Some(Shortcut::new(0x70 + i as u16, drawer_win::shortcut::MOD_CONTROL)), "{row:?}");
        }
    }
}
