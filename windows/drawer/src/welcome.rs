//! The window a new install starts with: set up as new or import from another device, which
//! tools are on, the one permission, then starting at login and looking for updates. Only
//! choices, each with a line about it: it isn't a tutorial.
//!
//! - The step it's on is `DrawerSettings::welcome`, so it's saved: Turn On… restarts Drawer, and
//!   the new copy comes back to the same step.
//! - Until it's done or closed, Clipmark and Typemark don't start (`Tools::set_clipmark_enabled`).
//!   Closing it keeps the choices made so far. The last step's are only taken once it was seen.
//! - Import comes before the tools, because a file says which of them are on.
//! - Syncing starts here too, with `sync::runner` doing the work. A PC with nothing of its own
//!   joins without asking; otherwise it says first what will change, as Settings does.

use crate::events::ShellEvent;
use crate::host::{DrawerCtx, DrawerUi, Tools, UiWindow};
use crate::settings::Step;
use crate::settings_window::permission_card;
use crate::sync::runner::{Ask, View, counted};
use crate::sync_ui::{found_line, joining_card};
use crate::transfer_ui::TransferUi;
use cropmark::app::commands::Command;
use drawer_shell::Proxy;
use drawer_shell::style::{Palette, palette};
use drawer_shell::theme::{accent, semibold};
use drawer_shell::widgets::{button, card, divider, glyph, icon_font, keycap, note, radio_mark, setting_row, shortcut_parts, switch};
use egui::{Align, Align2, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// Client size in points.
pub const SIZE: (f32, f32) = (600.0, 484.0);
const FOOT_H: f32 = 64.0;
const SIDE: i8 = 28;
const STEPS: [Step; 4] = [Step::Welcome, Step::Tools, Step::Permissions, Step::Ready];

pub struct WelcomeWindow {
    proxy: Proxy<ShellEvent>,
    start: Start,
    /// Continue was clicked with [`Start::Sync`]: the page about that is shown.
    syncing: bool,
    /// Connect was asked for in this frame; `sync` doesn't show it yet.
    connecting: bool,
    pub(crate) transfer: TransferUi,
    /// The last step's switches.
    login: bool,
    daily: bool,
    ui_access: bool,
    access_busy: bool,
    problem: Option<String>,
    /// Start the next page at its top.
    to_top: bool,
    app_icon: Option<egui::TextureHandle>,
    tray_icon: Option<(bool, egui::TextureHandle)>,
}

/// The ways to begin.
#[derive(Clone, Copy, PartialEq)]
enum Start {
    New,
    Sync,
    Import,
}

/// The step before or after `step`.
fn beside(step: Step, forward: bool) -> Option<Step> {
    let at = STEPS.iter().position(|s| *s == step)?;
    if forward { STEPS.get(at + 1).copied() } else { at.checked_sub(1).map(|i| STEPS[i]) }
}

impl WelcomeWindow {
    pub fn new(proxy: Proxy<ShellEvent>) -> Self {
        WelcomeWindow {
            proxy,
            start: Start::New,
            syncing: false,
            connecting: false,
            transfer: Default::default(),
            login: true,
            daily: true,
            ui_access: drawer_win::access::has_ui_access(),
            access_busy: false,
            problem: None,
            to_top: false,
            app_icon: None,
            tray_icon: None,
        }
    }

    /// The harness: as after Continue with "Sync with my other devices".
    pub(crate) fn show_sync(&mut self) {
        (self.start, self.syncing) = (Start::Sync, true);
    }

    /// The install for the permission didn't happen: `None` when the person said no.
    pub fn access_failed(&mut self, why: Option<String>) {
        self.access_busy = false;
        self.problem = why.map(|w| format!("Couldn't turn on working over administrator apps: {w}"));
    }

    fn go(&mut self, to: Option<Step>, app: &mut DrawerCtx) {
        if to.is_some() {
            app.tools.settings.welcome = to;
            self.problem = None;
            self.to_top = true;
        }
    }

    /// Takes the last step's choices, if it was seen, and lets the tools start.
    fn finish(&mut self, tools: &mut Tools) -> Result<(), String> {
        // Closed while the browser was open.
        tools.sync.cancel();
        let mut result = Ok(());
        if tools.settings.welcome == Some(Step::Ready) {
            if tools.updates.on {
                tools.settings.daily_updates = Some(self.daily);
            }
            if tools.login.get() != self.login {
                result = tools.login.set(self.login).map_err(|e| format!("Couldn't change Open at login: {e}"));
            }
        }
        tools.finish_welcome();
        result
    }

    fn title(&self, ui: &mut Ui, title: &str, line: &str) {
        ui.label(semibold(title, 26.0).color(palette(ui).text));
        ui.label(RichText::new(line).size(14.0).color(palette(ui).text_secondary));
        ui.add_space(12.0);
    }

    fn welcome(&mut self, ui: &mut Ui, app: &DrawerCtx) {
        let icon = self.app_icon.get_or_insert_with(|| {
            let size = (56.0 * ui.ctx().pixels_per_point()).round() as u32;
            texture(ui, "welcome-icon", size, &crate::icon::app_rgba(size))
        });
        let icon = icon.id();
        ui.horizontal(|ui| {
            ui.image((icon, vec2(56.0, 56.0)));
            ui.add_space(8.0);
            ui.vertical(|ui| self.title(ui, "Welcome to Drawer", "Screenshots, clipboard, snippets and recording in one app."));
        });
        let mut ways = vec![
            (Start::New, glyph::ADD, "Set up as new", "Start with every tool on. It takes a minute."),
            (Start::Sync, glyph::CLOUD, "Sync with my other devices", "Sign in to Google in your browser to get your snippets and settings, and keep them the same from now on."),
            (Start::Import, glyph::DOWNLOAD, "Import a file", "Bring your settings, snippets and clips once, from Settings › General › Export on a PC or Mac."),
        ];
        // A copy built from source may not be able to.
        if app.tools.sync.view() == View::CantSync {
            ways.remove(1);
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            for (start, icon, title, line) in ways {
                if choice(ui, icon, title, line, self.start == start) {
                    self.start = start;
                }
            }
        });
        if self.start == Start::Sync
            && let Some(problem) = &app.tools.sync.problem
        {
            ui.label(RichText::new(problem).size(12.0).color(palette(ui).warning));
        }
        if let Some(said) = self.transfer.said() {
            ui.label(RichText::new(said).size(12.0).color(palette(ui).warning));
        }
    }

    /// Signing in, and what came of it.
    fn sync(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        let sync = &app.tools.sync;
        match sync.view() {
            View::Waiting => {
                self.title(ui, "Finish in your browser", "Sign in to Google and choose Allow, then come back here.");
                card(ui, |ui| {
                    setting_row(ui, Some(glyph::CLOUD), "Google Drive", Some("Didn't your browser open?"), |ui| {
                        if button(ui, None, "Open Again").clicked() {
                            app.events.push(ShellEvent::Sync(Ask::OpenAgain));
                        }
                    })
                });
                note(ui, "Drawer gets a hidden folder of its own in your Google Drive and can't see your other files. The copy there isn't locked with a password, so don't keep passwords in snippets.");
            }
            View::Found { device, synced, joining } => {
                self.title(ui, "Found your other device", &found_line(&device, synced));
                joining_card(ui, &joining);
            }
            View::On { busy } => {
                let first = sync.last() == 0;
                let others: Vec<String> = sync.devices().into_iter().filter(|d| !d.here).map(|d| d.name).collect();
                let account = format!("Connected to {}.", sync.account());
                let (title, line) = match others.first() {
                    _ if first && busy => ("Syncing…", account),
                    _ if first => ("Not in sync yet", account),
                    Some(newest) => ("You're in sync", format!("{account} Last synced from {newest}.")),
                    None => ("You're in sync", format!("{account} This is your first device.")),
                };
                self.title(ui, title, &line);
                let library = app.tools.typemark.library();
                let snippets = format!("{} in {}.", counted(library.all().count(), "snippet"), counted(library.groups.len(), "group"));
                card(ui, |ui| {
                    synced_row(ui, glyph::FONT, "Snippets", &snippets, !first);
                    divider(ui);
                    synced_row(ui, glyph::SLIDERS, "Settings", "Appearance and the tools' options. Shortcuts sync only between PCs.", !first);
                });
                if let Some(problem) = &sync.problem {
                    ui.label(RichText::new(problem).size(12.0).color(palette(ui).warning));
                }
                note(ui, "Next, choose the tools for this device. You can change what syncs in Settings › Sync.");
            }
            _ => {}
        }
    }

    /// Before the page about syncing is drawn: a sign-in that ended goes back to the choices,
    /// which say why, and a PC with nothing of its own joins right away.
    fn follow_sync(&mut self, app: &mut DrawerCtx) {
        match app.tools.sync.view() {
            View::Off | View::SignIn | View::CantSync => self.syncing = false,
            View::Found { joining, .. } if joining.here == 0 => app.events.push(ShellEvent::Sync(Ask::Join)),
            _ => {}
        }
    }

    fn tools(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        self.title(ui, "Choose your tools", "Turn off any you don't want. You can change this later.");
        let tools = &mut *app.tools;
        card(ui, |ui| {
            let mut on = tools.settings.cropmark;
            let keys = tools.cropmark.settings().shortcut(Command::Area).map(|s| s.display());
            if tool_row(ui, glyph::CROP, "Cropmark", "Take screenshots and mark them up.", keys, &mut on) {
                tools.set_cropmark_enabled(on);
            }
            divider(ui);
            let mut on = tools.settings.clipmark;
            let keys = tools.clipmark.settings().shortcut.map(|s| s.display());
            if tool_row(ui, glyph::CLIPBOARD, "Clipmark", "Keeps what you copy, so you can paste it again. Encrypted, and only on this PC.", keys, &mut on) {
                tools.set_clipmark_enabled(on);
            }
            divider(ui);
            let mut on = tools.settings.typemark;
            // An example from the first snippets, unless an import replaced them.
            let example = tools.typemark.library().all().any(|(_, s)| s.abbreviation == ";date").then(|| ";date".to_string());
            if tool_row(ui, glyph::FONT, "Typemark", "Type a short abbreviation, get the full text. What you type isn't saved.", example, &mut on) {
                tools.set_typemark_enabled(on);
            }
            divider(ui);
            let mut on = tools.settings.screenmark;
            let keys = tools.screenmark.settings().area_shortcut.map(|s| s.display());
            if tool_row(ui, glyph::VIDEO, "Screenmark", "Record the screen, then trim it or make a GIF.", keys, &mut on) {
                tools.set_screenmark_enabled(on);
            }
        });
        if let Some(said) = self.transfer.said() {
            note(ui, said);
        }
    }

    fn permissions(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        self.title(ui, "One optional permission", "Drawer works without it. You can also turn it on later in Settings.");
        if permission_card(ui, self.ui_access, self.access_busy) {
            self.access_busy = true;
            self.problem = None;
            app.events.push(ShellEvent::SetUpAccess);
        }
        if !self.ui_access {
            note(ui, "Windows asks once for an administrator's approval. Drawer then moves to C:\\Program Files\\Drawer and restarts, and you'll come back to this page.");
        }
    }

    fn ready(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        self.title(ui, "Ready to go", "You can change all of this later in Settings.");
        card(ui, |ui| {
            setting_row(ui, Some(glyph::POWER), "Open at login", Some("Start Drawer when you sign in to Windows."), |ui| switch(ui, &mut self.login, accent()));
            // A copy built from source doesn't update itself.
            if app.tools.updates.on {
                divider(ui);
                setting_row(ui, Some(glyph::SYNC), "Look for updates once a day", Some("Asks GitHub for the newest version. You decide when to install."), |ui| {
                    switch(ui, &mut self.daily, accent())
                });
            }
        });
        ui.add_space(8.0);
        self.where_it_is(ui, app);
    }

    /// A piece of the taskbar with Drawer's icon ringed, and the shortcut that opens its panel.
    fn where_it_is(&mut self, ui: &mut Ui, app: &DrawerCtx) {
        let p = palette(ui);
        let dark = ui.visuals().dark_mode;
        if self.tray_icon.as_ref().is_none_or(|(d, _)| *d != dark) {
            let size = (18.0 * ui.ctx().pixels_per_point()).round() as u32;
            self.tray_icon = Some((dark, texture(ui, "welcome-tray", size, &crate::icon::tray_rgba(size, !dark))));
        }
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        let round = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
        let painter = ui.painter();
        painter.rect(bar, round, p.canvas, Stroke::new(1.0, p.card_border), StrokeKind::Inside);
        let y = bar.center().y;
        let now = drawer_win::files::LocalTime::now();
        let clock = painter.text(pos2(bar.right() - 16.0, y), Align2::RIGHT_CENTER, format!("{:02}:{:02}", now.hour, now.minute), FontId::proportional(12.0), p.text);
        let mut x = clock.left() - 24.0;
        // Volume and network, as Windows draws them.
        for g in [glyph::SOUND, '\u{E701}'] {
            painter.text(pos2(x, y), Align2::CENTER_CENTER, g, icon_font(15.0), p.text);
            x -= 28.0;
        }
        let ring = Rect::from_center_size(pos2(x - 6.0, y), vec2(34.0, 30.0));
        painter.rect(ring, 5.0, p.card, Stroke::new(2.0, accent()), StrokeKind::Inside);
        if let Some((_, icon)) = &self.tray_icon {
            painter.image(icon.id(), Rect::from_center_size(ring.center(), vec2(18.0, 18.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        painter.text(pos2(ring.left() - 18.0, y), Align2::CENTER_CENTER, '\u{E70E}', icon_font(11.0), p.text);
        ui.add_space(-ui.spacing().item_spacing.y - 1.0);
        egui::Frame::new()
            .fill(p.card)
            .stroke(Stroke::new(1.0, p.card_border))
            .corner_radius(CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 })
            .inner_margin(egui::Margin::symmetric(16, 4))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let keys = app.tools.settings.open_shortcut.map(|s| s.display());
                let line = if keys.is_some() { "Click its icon for the menu, or press the shortcut to find everything it does." } else { "Click its icon for the menu, which has everything it does." };
                setting_row(ui, None, "Drawer lives by the clock", Some(line), |ui| keys_from_the_right(ui, keys.as_deref()));
            });
    }

    fn foot(&mut self, ui: &mut Ui, step: Step, app: &mut DrawerCtx) {
        let importing = step == Step::Welcome && self.transfer.importing();
        let syncing = step == Step::Welcome && self.syncing;
        let sync = app.tools.sync.view();
        let number = STEPS.iter().position(|s| *s == step).unwrap_or(0) + 1;
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.label(RichText::new(format!("{number} of {}", STEPS.len())).size(12.0).color(palette(ui).text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (label, ready) = match step {
                    Step::Welcome if importing => self.transfer.next_import_step(),
                    Step::Welcome if syncing && matches!(sync, View::Found { .. }) => ("Start Syncing", true),
                    Step::Welcome if syncing => ("Continue", matches!(sync, View::On { .. }) && (app.tools.sync.last() > 0 || sync == View::On { busy: false })),
                    Step::Welcome => ("Continue", !self.transfer.choosing()),
                    Step::Ready => ("Done", true),
                    // Drawer is about to restart, or Windows is asking.
                    _ => ("Continue", !self.access_busy),
                };
                if ui.add_enabled_ui(ready, |ui| wide_button(ui, label, true)).inner {
                    match step {
                        Step::Welcome if importing => {
                            let proxy = self.proxy.clone();
                            if self.transfer.go_on_importing(app, Some(&proxy)) {
                                self.go(Some(Step::Tools), app);
                            }
                        }
                        Step::Welcome if syncing && matches!(sync, View::Found { .. }) => app.events.push(ShellEvent::Sync(Ask::Join)),
                        Step::Welcome if self.start == Start::Sync && !syncing => {
                            self.syncing = true;
                            self.to_top = true;
                            // Already syncing, after Back.
                            if !matches!(sync, View::On { .. }) {
                                app.events.push(ShellEvent::Sync(Ask::Connect));
                                self.connecting = true;
                            }
                        }
                        Step::Welcome if self.start == Start::Import => self.transfer.choose_file(app.window, Some(&self.proxy)),
                        Step::Ready => match self.finish(app.tools) {
                            Ok(()) => app.events.push(ShellEvent::CloseWindow(app.window)),
                            Err(e) => {
                                // Still here, to try again or go without it.
                                app.tools.settings.welcome = Some(Step::Ready);
                                self.login = app.tools.login.get();
                                self.problem = Some(e);
                            }
                        },
                        _ => {
                            self.syncing = false;
                            self.go(beside(step, true), app);
                        }
                    }
                }
                if (importing || syncing || step != Step::Welcome) && ui.add_enabled_ui(!self.access_busy, |ui| wide_button(ui, "Back", false)).inner {
                    if importing {
                        self.transfer.cancel_import();
                        self.to_top = true;
                    } else if syncing {
                        app.tools.sync.cancel();
                        self.syncing = false;
                        self.to_top = true;
                    } else {
                        self.go(beside(step, false), app);
                    }
                }
            });
        });
    }
}

fn texture(ui: &Ui, name: &str, size: u32, rgba: &[u8]) -> egui::TextureHandle {
    let image = egui::ColorImage::from_rgba_unmultiplied([size as usize; 2], rgba);
    ui.ctx().load_texture(name, image, egui::TextureOptions::LINEAR)
}

fn wide_button(ui: &mut Ui, label: &str, primary: bool) -> bool {
    let text = RichText::new(label).size(14.0);
    let button = if primary {
        egui::Button::new(text.color(egui::Color32::WHITE)).fill(accent()).stroke(Stroke::NONE)
    } else {
        egui::Button::new(text.color(palette(ui).text))
    };
    ui.add(button.corner_radius(4).min_size(vec2(104.0, 32.0))).clicked()
}

/// Keycaps in a row's control, which is laid out from the right.
fn keys_from_the_right(ui: &mut Ui, keys: Option<&str>) {
    ui.spacing_mut().item_spacing.x = 4.0;
    for part in keys.map(shortcut_parts).unwrap_or_default().iter().rev() {
        keycap(ui, part, 22.0);
    }
}

fn tool_row(ui: &mut Ui, icon: char, name: &str, line: &str, keys: Option<String>, on: &mut bool) -> bool {
    setting_row(ui, Some(icon), name, Some(line), |ui| {
        let clicked = switch(ui, on, accent());
        ui.add_space(6.0);
        keys_from_the_right(ui, keys.as_deref());
        clicked
    })
}

/// Something that syncs, with a tick once it did.
fn synced_row(ui: &mut Ui, icon: char, name: &str, line: &str, done: bool) {
    setting_row(ui, Some(icon), name, Some(line), |ui| {
        if done {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new("Synced").size(13.0).color(palette(ui).text_secondary));
            ui.label(RichText::new(glyph::CHECK).font(icon_font(14.0)).color(accent()));
        }
    });
}

/// One of the ways to start: a card to click, outlined in the accent when chosen.
fn choice(ui: &mut Ui, icon: char, title: &str, line: &str, chosen: bool) -> bool {
    let p: &Palette = palette(ui);
    let words = ui.available_width() - 18.0 - 26.0 - 16.0 - 16.0 - 18.0 - 18.0;
    let name = ui.painter().layout(title.into(), FontId::new(15.0, egui::FontFamily::Name(drawer_shell::theme::SEMIBOLD_FAMILY.into())), p.text, words);
    let about = ui.painter().layout(line.into(), FontId::proportional(12.0), p.text_secondary, words);
    let tall = name.size().y + 3.0 + about.size().y;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), (tall + 32.0).max(72.0)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, chosen, title));
    let fill = if response.hovered() { p.control_hover } else { p.card };
    let edge = if chosen {
        Stroke::new(2.0, accent())
    } else if response.has_focus() {
        Stroke::new(2.0, p.text_secondary)
    } else {
        Stroke::new(1.0, p.control_border)
    };
    ui.painter().rect(rect, 8.0, fill, edge, StrokeKind::Inside);
    let y = rect.center().y;
    ui.painter().text(pos2(rect.left() + 31.0, y), Align2::CENTER_CENTER, icon, icon_font(24.0), p.text);
    radio_mark(ui, pos2(rect.right() - 27.0, y), chosen, accent());
    let (left, top) = (rect.left() + 60.0, y - tall / 2.0);
    let below = top + name.size().y + 3.0;
    ui.painter().galley(pos2(left, top), name, p.text);
    ui.painter().galley(pos2(left, below), about, p.text_secondary);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

impl UiWindow<DrawerUi> for WelcomeWindow {
    fn ui(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        // `None` for the last frame, once it's done.
        let Some(step) = app.tools.settings.welcome else { return };
        if self.syncing && !std::mem::take(&mut self.connecting) {
            self.follow_sync(app);
        }
        let p = palette(ui);
        egui::Panel::bottom("welcome foot")
            .exact_size(FOOT_H)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(p.canvas).inner_margin(egui::Margin::symmetric(SIDE, 0)))
            .show(ui, |ui| self.foot(ui, step, app));
        // The buttons may have changed it.
        let Some(step) = app.tools.settings.welcome else { return };
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.window)).show(ui, |ui| {
            let mut area = egui::ScrollArea::vertical().id_salt("welcome page").auto_shrink([false, false]);
            if std::mem::take(&mut self.to_top) {
                area = area.vertical_scroll_offset(0.0);
            }
            area.show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: SIDE, right: SIDE, top: 16, bottom: 12 }).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    match step {
                        Step::Welcome if self.transfer.importing() => {
                            self.title(ui, "Import from another device", "Leave out anything you don't want here.");
                            let proxy = self.proxy.clone();
                            self.transfer.import_body(ui, app, Some(&proxy));
                        }
                        Step::Welcome if self.syncing => self.sync(ui, app),
                        Step::Welcome => self.welcome(ui, app),
                        Step::Tools => self.tools(ui, app),
                        Step::Permissions => self.permissions(ui, app),
                        Step::Ready => self.ready(ui, app),
                    }
                    if let Some(problem) = &self.problem {
                        ui.label(RichText::new(problem).size(12.0).color(p.warning));
                    }
                });
            });
        });
    }

    fn close_requested(&mut self, app: &mut DrawerCtx) -> bool {
        if let Err(e) = self.finish(app.tools) {
            eprintln!("{e}");
        }
        true
    }

    fn gpu_reset(&mut self) {
        self.app_icon = None;
        self.tray_icon = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::DrawerSettings;

    fn tools(step: Step, name: &str) -> Tools {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("welcome-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut tools = crate::app::harness_tools(DrawerSettings { welcome: Some(step), ..Default::default() }, &dir);
        tools.updates.on = true;
        tools
    }

    fn window() -> WelcomeWindow {
        WelcomeWindow::new(Proxy::from_fn(|_| true))
    }

    #[test]
    fn the_steps_in_order() {
        assert_eq!(beside(Step::Welcome, false), None);
        assert_eq!(beside(Step::Welcome, true), Some(Step::Tools));
        assert_eq!(beside(Step::Permissions, true), Some(Step::Ready));
        assert_eq!(beside(Step::Permissions, false), Some(Step::Tools));
        assert_eq!(beside(Step::Ready, true), None);
    }

    #[test]
    fn a_sign_in_that_ended_goes_back_to_the_choices() {
        let mut t = tools(Step::Welcome, "sync");
        let mut follow = |state: &str| {
            t.sync = crate::sync::runner::Sync::pretend(state).unwrap();
            let mut w = window();
            w.show_sync();
            let mut events = Vec::new();
            w.follow_sync(&mut DrawerCtx { tools: &mut t, events: &mut events, window: winit::window::WindowId::dummy() });
            (w.syncing, events.len())
        };
        assert_eq!(follow("off"), (false, 0), "said no, or it failed");
        assert_eq!(follow("waiting"), (true, 0));
        assert_eq!(follow("found"), (true, 0), "snippets here: asked first");
        assert_eq!(follow("on"), (true, 0));
    }

    #[test]
    fn closed_while_the_browser_is_open_nothing_syncs() {
        for state in ["waiting", "found"] {
            let mut t = tools(Step::Welcome, "sync-closed");
            t.sync = crate::sync::runner::Sync::pretend(state).unwrap();
            window().finish(&mut t).unwrap();
            assert!(!matches!(t.sync.view(), View::Waiting | View::Found { .. }), "{state}");
        }
    }

    #[test]
    fn done_takes_the_last_steps_choices() {
        let mut t = tools(Step::Ready, "done");
        let mut w = window();
        w.daily = false;
        w.finish(&mut t).unwrap();
        assert!(t.login.get());
        assert_eq!((t.settings.daily_updates, t.settings.welcome), (Some(false), None));
        assert!(t.clipmark.enabled() && t.typemark.enabled(), "every tool is on at first");
    }

    #[test]
    fn closed_early_nothing_unseen_is_switched_on() {
        let mut t = tools(Step::Tools, "early");
        t.set_typemark_enabled(false);
        window().finish(&mut t).unwrap();
        assert!(!t.login.get(), "Open at login wasn't shown yet");
        assert_eq!(t.settings.daily_updates, None, "so it's asked at the second start, as before");
        assert!(t.clipmark.enabled() && !t.typemark.enabled(), "the choices made are kept");
    }
}
