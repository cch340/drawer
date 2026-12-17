//! Drawer's Settings window: General (sign-in, which tools are on), Appearance (theme and
//! accent, for every tool), Cropmark, Clipmark, Shortcuts (every tool's, with the recorder),
//! About.
//!
//! Layout follows Cropmark's Mac Settings: grouped cards on a plain background, the accent
//! only on switches, radio buttons and the shortcut being recorded. The width is fixed; the
//! height follows the page.

use crate::events::ShellEvent;
use crate::host::{DrawerCtx, DrawerUi, UiWindow};
use clipmark::app::HistoryKey;
use clipmark::settings::{DEFAULT_SHORTCUT, MAX_CLIPS_CHOICES, WIN_V};
use cropmark::app::commands::Command;
use cropmark::settings::AfterCapture;
use cropmark::settings::shortcuts::{PRINT_SCREEN_WARNING, Shortcut, shortcut_warning};
use drawer_shell::Proxy;
use crate::settings::AccentChoice;
use drawer_shell::recorder::{Recorded, Recorder, RecorderResult};
use drawer_shell::theme::{ThemeChoice, accent};
use drawer_shell::widgets::{card, heading, note, radio_row, switch, switch_row};
use egui::{Align, Color32, Layout, RichText, Stroke, Ui, vec2};
use std::path::PathBuf;
use winit::event::WindowEvent;

/// Client width in points; the window scales it by the monitor's scale.
pub const WIDTH: f32 = 560.0;

const ORANGE: Color32 = Color32::from_rgb(0xE6, 0x7E, 0x22);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    General,
    Appearance,
    Cropmark,
    Clipmark,
    Shortcuts,
    About,
}

impl Page {
    pub const ALL: [Page; 6] = [Page::General, Page::Appearance, Page::Cropmark, Page::Clipmark, Page::Shortcuts, Page::About];

    pub fn title(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Appearance => "Appearance",
            Page::Cropmark => "Cropmark",
            Page::Clipmark => "Clipmark",
            Page::Shortcuts => "Shortcuts",
            Page::About => "About",
        }
    }

    /// A first guess at the client height in points, close enough that the window rarely
    /// needs to resize after its first frame.
    pub fn initial_height(self) -> f32 {
        match self {
            Page::General => 300.0,
            Page::Appearance => 330.0,
            Page::Cropmark => 500.0,
            Page::Clipmark => 600.0,
            Page::Shortcuts => 520.0,
            Page::About => 330.0,
        }
    }

    /// Whether the page is shown: a tool's page only while that tool is on.
    pub fn shown(self, cropmark: bool, clipmark: bool) -> bool {
        match self {
            Page::Cropmark => cropmark,
            Page::Clipmark => clipmark,
            _ => true,
        }
    }
}

/// A shortcut row in Settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    Cropmark(Command),
    /// Clipmark's history shortcut.
    Clipmark,
}


/// Records `s` for `row`, taking the same combination away from any other row (in either
/// tool), as Cropmark always did between its own commands.
pub fn assign_shortcut(tools: &mut crate::host::Tools, row: Row, s: Option<Shortcut>) {
    if let Some(s) = s {
        for c in Command::ALL {
            if Row::Cropmark(c) != row && tools.cropmark.settings().shortcut(c) == Some(s) {
                tools.cropmark.settings_mut().set_shortcut(c, None);
            }
        }
        if row != Row::Clipmark && tools.clipmark.settings().shortcut == Some(s) {
            tools.clipmark.settings_mut().shortcut = None;
        }
    }
    match row {
        Row::Cropmark(c) => tools.cropmark.settings_mut().set_shortcut(c, s),
        Row::Clipmark => tools.clipmark.settings_mut().shortcut = s,
    }
    tools.shortcuts_changed();
}

pub struct SettingsWindow {
    page: Page,
    recorder: Recorder<Row>,
    print_screen_setting: Option<u32>,
    proxy: Option<Proxy<ShellEvent>>,
    choosing_folder: bool,
    icon: Option<(u32, egui::TextureHandle)>,
    wanted: Option<(f32, f32)>,
    /// The ignored apps being edited, one per line.
    ignored_apps: Option<String>,
    /// "Clear History" was clicked once: ask again.
    confirm_clear: bool,
    /// Win+V was just turned off: say when Windows takes it back.
    win_v_turned_off: bool,
    /// The last thing that failed, shown on the page (cleared when the page changes).
    problem: Option<String>,
}

impl SettingsWindow {
    pub fn new(page: Page) -> Self {
        SettingsWindow {
            page,
            recorder: Recorder::default(),
            print_screen_setting: cropmark::app::registry::print_screen_setting(),
            proxy: None,
            choosing_folder: false,
            icon: None,
            wanted: None,
            ignored_apps: None,
            confirm_clear: false,
            win_v_turned_off: false,
            problem: None,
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
        }
    }

    pub fn recording(&self) -> Option<Row> {
        self.recorder.recording()
    }

    pub fn folder_picked(&mut self, path: Option<PathBuf>, settings: &mut cropmark::settings::Settings) {
        self.choosing_folder = false;
        if let Some(path) = path {
            settings.save_folder = path;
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

    /// Recording belongs to the Shortcuts page: leaving it ends the recording, so the global
    /// shortcuts come back.
    fn stop_recording_off_shortcuts(&mut self, app: &mut DrawerCtx) {
        if self.page != Page::Shortcuts {
            self.stop_recording(app);
        }
    }

    /// The page shown, moved to General if its tool was switched off.
    fn visible_page(&mut self, app: &DrawerCtx) {
        let (crop, clip) = (app.tools.settings.cropmark, app.tools.settings.clipmark);
        if !self.page.shown(crop, clip) {
            self.set_page(Page::General);
        }
    }

    fn choose_folder(&mut self, app: &mut DrawerCtx) {
        let Some(proxy) = self.proxy.clone() else { return };
        if self.choosing_folder {
            return;
        }
        self.choosing_folder = true;
        let window = app.window;
        let folder = app.tools.cropmark.settings().save_folder.clone();
        std::thread::spawn(move || {
            // On Windows a winit window id is its HWND.
            let parent = Parent(u64::from(window) as isize);
            let dialog = rfd::AsyncFileDialog::new().set_directory(&folder).set_parent(&parent);
            let path = pollster::block_on(dialog.pick_folder()).map(|f| f.path().to_path_buf());
            let _ = proxy.send_event(ShellEvent::FolderChosen { window, path });
        });
    }

    // ---- drawing ----

    fn tab_bar(&mut self, ui: &mut Ui, app: &DrawerCtx) {
        let (crop, clip) = (app.tools.settings.cropmark, app.tools.settings.clipmark);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for page in Page::ALL.into_iter().filter(|p| p.shown(crop, clip)) {
                let selected = self.page == page;
                let fill = if selected { ui.visuals().widgets.hovered.weak_bg_fill } else { Color32::TRANSPARENT };
                let text = RichText::new(page.title()).size(14.0);
                let text = if selected { text.strong() } else { text };
                let button = egui::Button::new(text).fill(fill).stroke(Stroke::NONE).min_size(vec2(72.0, 28.0));
                if ui.add(button).clicked() {
                    self.set_page(page);
                }
            }
        });
    }

    fn problem_line(&self, ui: &mut Ui) {
        if let Some(p) = &self.problem {
            ui.label(RichText::new(p).size(12.0).color(ORANGE));
        }
    }

    fn general(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        card(ui, |ui| {
            let mut login = app.tools.login.get();
            if switch_row(ui, "Open at login", &mut login, accent())
                && let Err(e) = app.tools.login.set(login)
            {
                self.problem = Some(format!("Couldn't change Open at login: {e}"));
            }
        });
        ui.add_space(10.0);
        heading(ui, "Tools");
        card(ui, |ui| {
            let mut crop = app.tools.settings.cropmark;
            if tool_row(ui, "Cropmark", "Screenshots and markup", &mut crop, accent()) {
                app.tools.set_cropmark_enabled(crop);
            }
            ui.separator();
            let mut clip = app.tools.settings.clipmark;
            if tool_row(ui, "Clipmark", "Clipboard history", &mut clip, accent()) {
                app.tools.set_clipmark_enabled(clip);
            }
        });
        note(ui, "A tool that's off has no shortcuts or menu items, and Clipmark stops keeping what you copy. Settings and history are kept.");
        self.problem_line(ui);
    }

    fn appearance(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        let settings = &mut app.tools.settings;
        heading(ui, "Theme");
        card(ui, |ui| {
            for (choice, title) in [(ThemeChoice::System, "Use Windows' setting"), (ThemeChoice::Light, "Light"), (ThemeChoice::Dark, "Dark")] {
                if radio_row(ui, title, settings.theme == choice, accent()) {
                    settings.theme = choice;
                }
            }
        });
        ui.add_space(10.0);
        heading(ui, "Accent color");
        card(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                for choice in AccentChoice::ALL {
                    if swatch(ui, choice, settings.accent == choice) {
                        settings.accent = choice;
                    }
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new(settings.accent.title()).size(12.0).weak());
            ui.add_space(2.0);
        });
        note(ui, "Every tool uses this color for switches, selections and the shortcut being recorded. Annotation colors in the editor don't change.");
    }

    fn capture(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        let settings = app.tools.cropmark.settings_mut();
        heading(ui, "After capturing");
        card(ui, |ui| {
            for option in AfterCapture::ALL {
                if radio_row(ui, option.title(), settings.after_capture == option, accent()) {
                    settings.after_capture = option;
                }
            }
        });
        note(ui, "Applies to area, full-screen, last-area and scrolling captures. Copy Text always copies text.");
        ui.add_space(10.0);
        heading(ui, "Options");
        card(ui, |ui| {
            switch_row(ui, "Play shutter sound", &mut settings.play_sound, accent());
            ui.separator();
            switch_row(ui, "Close the editor after copying", &mut settings.close_editor_after_copy, accent());
        });
        ui.add_space(10.0);
        heading(ui, "Save folder");
        let mut choose = false;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let path = settings.save_folder.display().to_string();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    choose = ui.add_enabled(!self.choosing_folder, egui::Button::new("Choose…")).clicked();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(path.as_str()).truncate()).on_hover_text(path.as_str());
                    });
                });
            });
        });
        note(ui, "Also where Save… starts in the editor.");
        if choose {
            self.choose_folder(app);
        }
    }

    fn clipboard(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        let clipmark = &mut app.tools.clipmark;
        card(ui, |ui| {
            let mut keep = !clipmark.settings().paused;
            if switch_row(ui, "Keep clipboard history", &mut keep, accent()) {
                clipmark.settings_mut().paused = !keep;
            }
            ui.separator();
            switch_row(ui, "Hide from screenshots and screen sharing", &mut clipmark.settings_mut().hide_from_capture, accent());
        });
        note(ui, "Hidden, the history shows as a blank area in screenshots, recordings and shared screens (Teams, Zoom, Meet, Discord). You still see it.");
        ui.add_space(10.0);
        heading(ui, "History");
        let unpinned = clipmark.unpinned_clips();
        let mut clear = false;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(28.0);
                ui.label("Clips to keep");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let max = &mut clipmark.settings_mut().max_clips;
                    egui::ComboBox::from_id_salt("max-clips").selected_text(max.to_string()).width(90.0).show_ui(ui, |ui| {
                        for n in MAX_CLIPS_CHOICES {
                            ui.selectable_value(max, n, n.to_string());
                        }
                    });
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.set_min_height(28.0);
                let what = match unpinned {
                    0 => "No clips to clear".to_string(),
                    1 => "1 clip, not counting pinned ones".to_string(),
                    n => format!("{n} clips, not counting pinned ones"),
                };
                ui.label(what);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.confirm_clear {
                        if ui.button("Cancel").clicked() {
                            self.confirm_clear = false;
                        }
                        let danger = egui::Button::new(RichText::new("Clear").color(Color32::WHITE)).fill(Color32::from_rgb(0xC4, 0x2B, 0x1C));
                        if ui.add(danger).clicked() {
                            clear = true;
                        }
                    } else if ui.add_enabled(unpinned > 0, egui::Button::new("Clear History…")).clicked() {
                        self.confirm_clear = true;
                    }
                });
            });
        });
        note(ui, "Older clips are deleted once there are more. Pinned clips are always kept.");
        if clear {
            clipmark.clear_history();
            self.confirm_clear = false;
        }
        ui.add_space(10.0);
        heading(ui, "Don't keep copies from these apps");
        let text = self.ignored_apps.get_or_insert_with(|| clipmark.settings().ignored_apps_text());
        card(ui, |ui| {
            let edit = egui::TextEdit::multiline(text).desired_rows(4).desired_width(f32::INFINITY).frame(egui::Frame::NONE);
            if ui.add(edit).changed() {
                clipmark.settings_mut().set_ignored_apps_text(text);
            }
        });
        note(ui, "One app per line, by its file name (KeePassXC.exe). Password managers mark most copies as private, and those are never kept; this catches the ones that don't.");
    }

    fn shortcuts(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        let mut clicked: Option<Row> = None;
        let mut show_print_screen_button = false;
        let (crop_on, clip_on) = (app.tools.settings.cropmark, app.tools.settings.clipmark);
        if crop_on {
            heading(ui, "Cropmark");
            card(ui, |ui| {
                for (i, c) in Command::ALL.into_iter().enumerate() {
                    if i > 0 {
                        ui.separator();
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
            ui.add_space(10.0);
        }
        let mut restart_explorer = false;
        if clip_on {
            heading(ui, "Clipmark");
            card(ui, |ui| {
                let clipmark = &app.tools.clipmark;
                let shortcut = clipmark.settings().shortcut;
                let warning = clipmark.is_taken(HistoryKey::Main).then_some("Another app or Windows already uses this shortcut.");
                if self.shortcut_row(ui, Row::Clipmark, "Show Clipboard History", shortcut, warning) {
                    clicked = Some(Row::Clipmark);
                }
                ui.separator();
                let mut win_v = clipmark.settings().win_v;
                if switch_row(ui, "Win+V opens it too", &mut win_v, accent()) {
                    match app.tools.clipmark.set_win_v(win_v) {
                        Ok(()) => self.win_v_turned_off = !win_v,
                        Err(e) => self.problem = Some(format!("Couldn't change Win+V: {e}")),
                    }
                }
                let clipmark = &app.tools.clipmark;
                if win_v && clipmark.is_taken(HistoryKey::WinV) {
                    ui.label(
                        RichText::new("Windows still has Win+V for its own clipboard history. It lets go when File Explorer restarts, or after you sign out and in again.")
                            .size(12.0)
                            .color(ORANGE),
                    );
                    ui.horizontal(|ui| {
                        restart_explorer = ui.button("Restart File Explorer").clicked();
                        ui.label(RichText::new("Its open windows close.").size(12.0).weak());
                    });
                    ui.add_space(4.0);
                } else if win_v {
                    note(ui, "Windows' own clipboard history no longer opens with Win+V.");
                } else if self.win_v_turned_off {
                    note(ui, "Windows' clipboard history gets Win+V back when File Explorer restarts, or after you sign out and in again.");
                }
            });
            ui.add_space(4.0);
        }
        note(ui, "Click a shortcut, then press the new keys. Delete removes it, Esc keeps the old one.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Restore Defaults").clicked() {
                self.stop_recording(app);
                app.tools.cropmark.settings_mut().restore_default_shortcuts();
                app.tools.clipmark.settings_mut().shortcut = Some(DEFAULT_SHORTCUT);
                app.tools.shortcuts_changed();
            }
            if show_print_screen_button && ui.button("Open keyboard settings").clicked() {
                open_keyboard_settings();
            }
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

    /// One shortcut: its title (and any warning) on the left, the button that records it on
    /// the right. True when the button was clicked.
    fn shortcut_row(&self, ui: &mut Ui, row: Row, title: &str, shortcut: Option<Shortcut>, warning: Option<&str>) -> bool {
        let recording = self.recorder.is_recording(row);
        let mut clicked = false;
        ui.horizontal_top(|ui| {
            let button_width = 170.0;
            ui.allocate_ui_with_layout(vec2((ui.available_width() - button_width - 8.0).max(60.0), 0.0), Layout::top_down(Align::Min), |ui| {
                ui.add_space(4.0);
                ui.label(title);
                if let Some(w) = warning {
                    ui.label(RichText::new(w).size(12.0).color(ORANGE));
                }
                ui.add_space(4.0);
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let text = if recording { "Type shortcut…".to_string() } else { shortcut.map_or("None".to_string(), |s| s.display()) };
                let mut button = egui::Button::new(text).min_size(vec2(button_width, 26.0));
                if recording {
                    button = button.stroke(Stroke::new(1.5, accent()));
                }
                clicked = ui.add(button).clicked();
            });
        });
        clicked
    }

    fn about(&mut self, ui: &mut Ui) {
        let ppp = ui.ctx().pixels_per_point();
        let size_px = (96.0 * ppp).round() as u32;
        if self.icon.as_ref().is_none_or(|(s, _)| *s != size_px) {
            let image = egui::ColorImage::from_rgba_unmultiplied([size_px as usize, size_px as usize], &crate::icon::app_rgba(size_px));
            let tex = ui.ctx().load_texture("about-icon", image, egui::TextureOptions::LINEAR);
            self.icon = Some((size_px, tex));
        }
        ui.vertical_centered(|ui| {
            ui.add_space(12.0);
            if let Some((_, tex)) = &self.icon {
                ui.image((tex.id(), vec2(96.0, 96.0)));
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Drawer").size(24.0).strong());
            ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).weak());
            ui.add_space(8.0);
            ui.label("Cropmark: screenshots and markup");
            ui.label("Clipmark: clipboard history");
            ui.add_space(12.0);
        });
    }
}

impl UiWindow<DrawerUi> for SettingsWindow {
    fn ui(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        let ctx = ui.ctx().clone();
        let frame = egui::Frame::new().fill(ctx.global_style().visuals.panel_fill).inner_margin(egui::Margin::same(16));
        self.visible_page(app);
        self.stop_recording_off_shortcuts(app);
        let mut used = self.page.initial_height();
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let content = ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                self.tab_bar(ui, app);
                ui.add_space(10.0);
                match self.page {
                    Page::General => self.general(ui, app),
                    Page::Appearance => self.appearance(ui, app),
                    Page::Cropmark => self.capture(ui, app),
                    Page::Clipmark => self.clipboard(ui, app),
                    Page::Shortcuts => self.shortcuts(ui, app),
                    Page::About => self.about(ui),
                }
            });
            used = content.response.rect.height() + 32.0;
        });
        self.wanted = Some((WIDTH, used.ceil()));
    }

    fn raw_event(&mut self, event: &WindowEvent, app: &mut DrawerCtx) -> bool {
        match event {
            WindowEvent::Focused(false) => {
                self.stop_recording(app);
                return false;
            }
            WindowEvent::Focused(true) => {
                self.print_screen_setting = cropmark::app::registry::print_screen_setting();
                // Explorer may have let go of Win+V since: try it again.
                if app.tools.clipmark.settings().win_v && app.tools.clipmark.is_taken(HistoryKey::WinV) {
                    app.tools.clipmark.shortcuts_changed();
                }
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

    fn wanted_inner_size(&mut self) -> Option<(f32, f32)> {
        self.wanted
    }

    fn close_requested(&mut self, app: &mut DrawerCtx) -> bool {
        self.stop_recording(app);
        true
    }

    fn gpu_reset(&mut self) {
        self.icon = None;
    }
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
        p.circle_stroke(center, 14.0, Stroke::new(2.0, ui.visuals().text_color()));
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

/// A tool's name and what it does on the left, its switch on the right. True when clicked.
fn tool_row(ui: &mut Ui, name: &str, what: &str, on: &mut bool, accent: Color32) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        ui.vertical(|ui| {
            ui.add_space(3.0);
            ui.label(RichText::new(name).strong());
            ui.label(RichText::new(what).size(12.0).weak());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            clicked = switch(ui, on, accent);
        });
    });
    clicked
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
struct Parent(isize);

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
            assert!(page.initial_height() > 100.0);
        }
        assert!(!Page::Cropmark.shown(false, true) && Page::Cropmark.shown(true, false));
        assert!(!Page::Clipmark.shown(true, false) && Page::Clipmark.shown(false, true));
        assert!(Page::Shortcuts.shown(false, false) && Page::General.shown(false, false));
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
        let _ = LoginStore::Local(false);
    }
}
