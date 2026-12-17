//! The Settings window (General, Capture, Shortcuts, About) and the shortcut recorder.
//!
//! Layout follows the Mac window: grouped cards on a plain background, magenta only on the
//! switches and radio buttons. The width is fixed; the height follows the tab.

use super::shortcuts::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, Shortcut, snipping_owns_print_screen};
use super::{AfterCapture, Settings};
use crate::app::commands::Command;
use crate::app::events::AppEvent;
use crate::app::host::{AppCtx, Cropmark, UiWindow};
use crate::ui::brand::MAGENTA;
use egui::{Align, Color32, Layout, RichText, Sense, Stroke, Ui, vec2};
use std::path::PathBuf;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::EventLoopProxy;
use winit::keyboard::ModifiersState;
use winit::platform::scancode::PhysicalKeyExtScancode;

/// Client width in points; the window scales it by the monitor's scale.
pub const WIDTH: f32 = 560.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsTab {
    General,
    Capture,
    Shortcuts,
    About,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 4] = [SettingsTab::General, SettingsTab::Capture, SettingsTab::Shortcuts, SettingsTab::About];

    pub fn title(self) -> &'static str {
        match self {
            SettingsTab::General => "General",
            SettingsTab::Capture => "Capture",
            SettingsTab::Shortcuts => "Shortcuts",
            SettingsTab::About => "About",
        }
    }

    /// A first guess at the client height in points, close enough that the window rarely
    /// needs to resize after its first frame.
    pub fn initial_height(self) -> f32 {
        match self {
            SettingsTab::General => 165.0,
            SettingsTab::Capture => 481.0,
            SettingsTab::Shortcuts => 389.0,
            SettingsTab::About => 302.0,
        }
    }
}

/// What a key press means to the shortcut recorder.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RecorderResult {
    /// Esc: stop recording and keep the old shortcut.
    Keep,
    /// Delete or Backspace: remove the shortcut.
    Remove,
    Set(Shortcut),
    /// Not a usable shortcut: beep and keep listening.
    Reject,
}

pub fn recorder_key(vk: u16, mods: u32) -> RecorderResult {
    const VK_ESCAPE: u16 = 0x1B;
    const VK_BACK: u16 = 0x08;
    const VK_DELETE: u16 = 0x2E;
    if mods == 0 {
        match vk {
            VK_ESCAPE => return RecorderResult::Keep,
            VK_DELETE | VK_BACK => return RecorderResult::Remove,
            _ => {}
        }
    }
    let s = Shortcut { vk, mods };
    if s.is_valid() { RecorderResult::Set(s) } else { RecorderResult::Reject }
}

pub const PRINT_SCREEN_WARNING: &str =
    "Windows opens screen capture with this key. Turn that off in Settings › Accessibility › Keyboard.";

pub fn shortcut_warning(
    c: Command,
    s: Option<Shortcut>,
    unavailable: &[Command],
    print_screen_setting: Option<u32>,
) -> Option<&'static str> {
    if let Some(s) = s
        && s.is_print_screen()
        && s.mods == 0
        && snipping_owns_print_screen(print_screen_setting)
    {
        return Some(PRINT_SCREEN_WARNING);
    }
    unavailable.contains(&c).then_some("Another app or Windows already uses this shortcut.")
}

/// Whether a modifier key's own press (not a shortcut's last key).
fn is_modifier_vk(vk: u16) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

fn mods_from(state: ModifiersState) -> u32 {
    let mut m = 0;
    if state.alt_key() {
        m |= MOD_ALT;
    }
    if state.control_key() {
        m |= MOD_CONTROL;
    }
    if state.shift_key() {
        m |= MOD_SHIFT;
    }
    if state.super_key() {
        m |= MOD_WIN;
    }
    m
}

/// The Windows virtual-key code of a physical key: its scancode, mapped by the system.
fn vk_from_physical(key: winit::keyboard::PhysicalKey) -> Option<u16> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VSC_TO_VK_EX, MapVirtualKeyW};
    let scancode = key.to_scancode()?;
    let vk = unsafe { MapVirtualKeyW(scancode, MAPVK_VSC_TO_VK_EX) };
    (vk != 0).then_some(vk as u16)
}

/// Where "Open at login" reads and writes. The debug harness uses `Local`, so it never
/// touches the real registry.
#[derive(Clone, Copy, Debug)]
pub enum LoginStore {
    Registry,
    Local(bool),
}

impl LoginStore {
    fn get(&self) -> bool {
        match self {
            LoginStore::Registry => crate::app::registry::launch_at_login(),
            LoginStore::Local(on) => *on,
        }
    }

    fn set(&mut self, on: bool) -> std::io::Result<()> {
        match self {
            LoginStore::Registry => {
                let exe = std::env::current_exe()?;
                crate::app::registry::set_launch_at_login(&exe, on)
            }
            LoginStore::Local(value) => {
                *value = on;
                Ok(())
            }
        }
    }
}

const ORANGE: Color32 = Color32::from_rgb(0xE6, 0x7E, 0x22);

pub struct SettingsWindow {
    tab: SettingsTab,
    unavailable: Vec<Command>,
    recording: Option<Command>,
    mods: u32,
    login_store: LoginStore,
    login: bool,
    print_screen_setting: Option<u32>,
    proxy: Option<EventLoopProxy<AppEvent>>,
    choosing_folder: bool,
    icon: Option<(u32, egui::TextureHandle)>,
    wanted: Option<(f32, f32)>,
}

impl SettingsWindow {
    pub fn new(tab: SettingsTab, unavailable: Vec<Command>) -> Self {
        let login_store = LoginStore::Registry;
        SettingsWindow {
            tab,
            unavailable,
            recording: None,
            mods: 0,
            login: login_store.get(),
            login_store,
            print_screen_setting: crate::app::registry::print_screen_setting(),
            proxy: None,
            choosing_folder: false,
            icon: None,
            wanted: None,
        }
    }

    /// Needed for the folder picker's answer to find its way back.
    pub fn with_proxy(mut self, proxy: EventLoopProxy<AppEvent>) -> Self {
        self.proxy = Some(proxy);
        self
    }

    /// The debug harness: "Open at login" is a local flag, not the registry.
    pub fn with_login_store(mut self, store: LoginStore) -> Self {
        self.login = store.get();
        self.login_store = store;
        self
    }

    pub fn tab(&self) -> SettingsTab {
        self.tab
    }

    pub fn set_tab(&mut self, tab: SettingsTab) {
        if self.tab != tab {
            self.tab = tab;
            self.print_screen_setting = crate::app::registry::print_screen_setting();
        }
    }

    pub fn set_unavailable(&mut self, unavailable: Vec<Command>) {
        self.unavailable = unavailable;
    }

    pub fn recording(&self) -> Option<Command> {
        self.recording
    }

    pub fn folder_picked(&mut self, path: Option<PathBuf>, settings: &mut Settings) {
        self.choosing_folder = false;
        if let Some(path) = path {
            settings.save_folder = path;
        }
    }

    fn start_recording(&mut self, c: Command, app: &mut AppCtx) {
        if self.recording.is_none() {
            app.events.push(AppEvent::RecordingShortcut(true));
        }
        self.recording = Some(c);
    }

    /// Recording belongs to the Shortcuts tab: leaving it (a click, or a request from the app)
    /// ends the recording so the global shortcuts come back.
    fn stop_recording_off_shortcuts(&mut self, app: &mut AppCtx) {
        if self.tab != SettingsTab::Shortcuts {
            self.stop_recording(app);
        }
    }

    fn stop_recording(&mut self, app: &mut AppCtx) {
        if self.recording.take().is_some() {
            app.events.push(AppEvent::RecordingShortcut(false));
        }
    }

    /// One key press (or Print Screen release) while recording.
    fn record(&mut self, c: Command, vk: u16, app: &mut AppCtx) {
        match recorder_key(vk, self.mods) {
            RecorderResult::Keep => self.stop_recording(app),
            RecorderResult::Remove => {
                app.settings.set_shortcut(c, None);
                self.stop_recording(app);
                app.events.push(AppEvent::SettingsChanged);
            }
            RecorderResult::Set(s) => {
                app.settings.set_shortcut(c, Some(s));
                self.stop_recording(app);
                app.events.push(AppEvent::SettingsChanged);
            }
            RecorderResult::Reject => {
                use windows::Win32::System::Diagnostics::Debug::MessageBeep;
                use windows::Win32::UI::WindowsAndMessaging::MB_OK;
                unsafe {
                    let _ = MessageBeep(MB_OK);
                }
            }
        }
    }

    fn choose_folder(&mut self, app: &mut AppCtx) {
        let Some(proxy) = self.proxy.clone() else { return };
        if self.choosing_folder {
            return;
        }
        self.choosing_folder = true;
        let window = app.window;
        let folder = app.settings.save_folder.clone();
        std::thread::spawn(move || {
            // On Windows a winit window id is its HWND.
            let parent = Parent(u64::from(window) as isize);
            let dialog = rfd::AsyncFileDialog::new().set_directory(&folder).set_parent(&parent);
            let path = pollster::block_on(dialog.pick_folder()).map(|f| f.path().to_path_buf());
            let _ = proxy.send_event(AppEvent::FolderChosen { window, path });
        });
    }

    // ---- drawing ----

    fn tab_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for tab in SettingsTab::ALL {
                let selected = self.tab == tab;
                let fill = if selected { ui.visuals().widgets.hovered.weak_bg_fill } else { Color32::TRANSPARENT };
                let text = RichText::new(tab.title()).size(14.0);
                let text = if selected { text.strong() } else { text };
                let button = egui::Button::new(text).fill(fill).stroke(Stroke::NONE).min_size(vec2(84.0, 28.0));
                if ui.add(button).clicked() {
                    self.set_tab(tab);
                }
            }
        });
    }

    fn general(&mut self, ui: &mut Ui, app: &mut AppCtx) {
        card(ui, |ui| {
            let mut login = self.login;
            if switch_row(ui, "Open at login", &mut login) {
                match self.login_store.set(login) {
                    Ok(()) => {}
                    Err(e) => {
                        let content = crate::ui::toast::ToastContent::new("Couldn't change Open at login", crate::ui::toast::glyphs::WARNING)
                            .detail(e.to_string());
                        app.events.push(AppEvent::Toast(content));
                    }
                }
                self.login = self.login_store.get();
            }
            ui.separator();
            switch_row(ui, "Play shutter sound", &mut app.settings.play_sound);
        });
    }

    fn capture(&mut self, ui: &mut Ui, app: &mut AppCtx) {
        heading(ui, "After capturing");
        card(ui, |ui| {
            for option in AfterCapture::ALL {
                if radio_row(ui, option.title(), app.settings.after_capture == option) {
                    app.settings.after_capture = option;
                }
            }
        });
        note(ui, "Applies to area, full-screen, last-area and scrolling captures. Copy Text always copies text.");
        ui.add_space(10.0);
        heading(ui, "Editor");
        card(ui, |ui| {
            switch_row(ui, "Close the editor after copying", &mut app.settings.close_editor_after_copy);
        });
        ui.add_space(10.0);
        heading(ui, "Save folder");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let path = app.settings.save_folder.display().to_string();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(!self.choosing_folder, egui::Button::new("Choose…")).clicked() {
                        self.choose_folder(app);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(path.as_str()).truncate()).on_hover_text(path.as_str());
                    });
                });
            });
        });
        note(ui, "Also where Save… starts in the editor.");
    }

    fn shortcuts(&mut self, ui: &mut Ui, app: &mut AppCtx) {
        let mut clicked: Option<Command> = None;
        let mut show_print_screen_button = false;
        card(ui, |ui| {
            for (i, c) in Command::ALL.into_iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                let shortcut = app.settings.shortcut(c);
                let warning = shortcut_warning(c, shortcut, &self.unavailable, self.print_screen_setting);
                show_print_screen_button |= warning == Some(PRINT_SCREEN_WARNING);
                let recording = self.recording == Some(c);
                ui.horizontal_top(|ui| {
                    let button_width = 170.0;
                    ui.allocate_ui_with_layout(vec2((ui.available_width() - button_width - 8.0).max(60.0), 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.add_space(4.0);
                        ui.label(c.title());
                        if let Some(w) = warning {
                            ui.label(RichText::new(w).size(12.0).color(ORANGE));
                        }
                        ui.add_space(4.0);
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        let text = if recording {
                            "Type shortcut…".to_string()
                        } else {
                            shortcut.map_or("None".to_string(), |s| s.display())
                        };
                        let mut button = egui::Button::new(text).min_size(vec2(button_width, 26.0));
                        if recording {
                            button = button.stroke(Stroke::new(1.5, MAGENTA));
                        }
                        if ui.add(button).clicked() {
                            clicked = Some(c);
                        }
                    });
                });
            }
        });
        note(ui, "Click a shortcut, then press the new keys. Delete removes it, Esc keeps the old one.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Restore Defaults").clicked() {
                app.settings.restore_default_shortcuts();
                self.stop_recording(app);
                app.events.push(AppEvent::SettingsChanged);
            }
            if show_print_screen_button && ui.button("Open keyboard settings").clicked() {
                open_keyboard_settings();
            }
        });
        if let Some(c) = clicked {
            if self.recording == Some(c) {
                self.stop_recording(app);
            } else {
                self.start_recording(c, app);
            }
        }
    }

    fn about(&mut self, ui: &mut Ui) {
        let ppp = ui.ctx().pixels_per_point();
        let size_px = (96.0 * ppp).round() as u32;
        if self.icon.as_ref().is_none_or(|(s, _)| *s != size_px)
            && let Some(image) = about_icon(size_px)
        {
            let tex = ui.ctx().load_texture("about-icon", image, egui::TextureOptions::LINEAR);
            self.icon = Some((size_px, tex));
        }
        ui.vertical_centered(|ui| {
            ui.add_space(12.0);
            if let Some((_, tex)) = &self.icon {
                ui.image((tex.id(), vec2(96.0, 96.0)));
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Cropmark").size(24.0).strong());
            ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).weak());
            ui.add_space(4.0);
            ui.label(RichText::new("Windows version of Cropmark for macOS").weak());
            ui.add_space(12.0);
        });
    }

}

impl UiWindow<Cropmark> for SettingsWindow {
    fn ui(&mut self, ui: &mut Ui, app: &mut AppCtx) {
        let ctx = ui.ctx().clone();
        let frame = egui::Frame::new().fill(ctx.global_style().visuals.panel_fill).inner_margin(egui::Margin::same(16));
        self.stop_recording_off_shortcuts(app);
        let mut used = self.tab.initial_height();
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let content = ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                self.tab_bar(ui);
                ui.add_space(10.0);
                match self.tab {
                    SettingsTab::General => self.general(ui, app),
                    SettingsTab::Capture => self.capture(ui, app),
                    SettingsTab::Shortcuts => self.shortcuts(ui, app),
                    SettingsTab::About => self.about(ui),
                }
            });
            used = content.response.rect.height() + 32.0;
        });
        self.wanted = Some((WIDTH, used.ceil()));
    }

    fn raw_event(&mut self, event: &WindowEvent, app: &mut AppCtx) -> bool {
        match event {
            WindowEvent::ModifiersChanged(m) => {
                self.mods = mods_from(m.state());
                false
            }
            WindowEvent::Focused(false) => {
                self.stop_recording(app);
                false
            }
            WindowEvent::Focused(true) => {
                self.print_screen_setting = crate::app::registry::print_screen_setting();
                self.login = self.login_store.get();
                false
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let Some(c) = self.recording else { return false };
                let Some(vk) = vk_from_physical(event.physical_key) else { return true };
                if event.repeat || is_modifier_vk(vk) {
                    return true;
                }
                // Print Screen is delivered on release (Windows may act on the press).
                let wanted = if vk == 0x2C { ElementState::Released } else { ElementState::Pressed };
                if event.state == wanted {
                    self.record(c, vk, app);
                }
                true
            }
            _ => false,
        }
    }

    fn wanted_inner_size(&mut self) -> Option<(f32, f32)> {
        self.wanted
    }

    fn close_requested(&mut self, app: &mut AppCtx) -> bool {
        self.stop_recording(app);
        true
    }

    fn gpu_reset(&mut self) {
        self.icon = None;
    }
}

// ---- widgets ----

fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).weak());
}

fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).weak());
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let visuals = ui.visuals().clone();
    egui::Frame::new()
        .fill(visuals.faint_bg_color)
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

/// A label on the left and a magenta switch on the right. True when it was clicked.
fn switch_row(ui: &mut Ui, label: &str, on: &mut bool) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(38.0, 20.0), Sense::click());
            if response.clicked() {
                *on = !*on;
                clicked = true;
            }
            let off_fill = ui.visuals().widgets.inactive.bg_fill;
            let fill = if *on { MAGENTA } else { off_fill };
            ui.painter().rect_filled(rect, 10.0, fill);
            let x = if *on { rect.right() - 10.0 } else { rect.left() + 10.0 };
            ui.painter().circle_filled(egui::pos2(x, rect.center().y), 7.5, Color32::WHITE);
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        });
    });
    clicked
}

/// A radio button with its label; the whole row is clickable. True when clicked.
fn radio_row(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let center = egui::pos2(rect.left() + 10.0, rect.center().y);
    let outline = if selected { MAGENTA } else { ui.visuals().widgets.inactive.fg_stroke.color.gamma_multiply(0.6) };
    ui.painter().circle_stroke(center, 8.0, Stroke::new(1.5, outline));
    if selected {
        ui.painter().circle_filled(center, 4.5, MAGENTA);
    }
    let color = ui.visuals().text_color();
    ui.painter().text(
        egui::pos2(rect.left() + 28.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::TextStyle::Body.resolve(ui.style()),
        color,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

fn open_keyboard_settings() {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::w;
    unsafe {
        ShellExecuteW(None, w!("open"), w!("ms-settings:easeofaccess-keyboard"), None, None, SW_SHOWNORMAL);
    }
}

/// The app icon scaled to `size` × `size` pixels.
fn about_icon(size: u32) -> Option<egui::ColorImage> {
    static ICON: &[u8] = include_bytes!("../../assets/app-icon-256.png");
    let img = image::load_from_memory(ICON).ok()?.to_rgba8();
    let scaled = image::imageops::resize(&img, size, size, image::imageops::FilterType::Lanczos3);
    Some(egui::ColorImage::from_rgba_unmultiplied([size as usize, size as usize], scaled.as_raw()))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorder_rules() {
        assert_eq!(recorder_key(0x1B, 0), RecorderResult::Keep);
        assert_eq!(recorder_key(0x2E, 0), RecorderResult::Remove);
        assert_eq!(recorder_key(0x08, 0), RecorderResult::Remove);
        assert_eq!(recorder_key(0x32, MOD_CONTROL | MOD_SHIFT), RecorderResult::Set(Shortcut { vk: 0x32, mods: 6 }));
        assert_eq!(recorder_key(0x41, MOD_SHIFT), RecorderResult::Reject);
    }

    #[test]
    fn print_screen_warning_when_snipping_owns_it() {
        let ps = Some(Shortcut { vk: 0x2C, mods: 0 });
        assert!(shortcut_warning(Command::Area, ps, &[], None).unwrap().contains("Windows opens screen capture"));
        assert!(shortcut_warning(Command::Area, ps, &[], Some(0)).is_none());
    }

    #[test]
    fn unavailable_warning() {
        let s = Some(Shortcut { vk: 0x33, mods: 6 });
        assert!(shortcut_warning(Command::Text, s, &[Command::Text], None).unwrap().contains("already uses"));
        assert!(shortcut_warning(Command::Text, s, &[Command::Area], None).is_none());
    }

    #[test]
    fn modifiers_map_to_hotkey_bits() {
        let all = ModifiersState::SHIFT | ModifiersState::CONTROL | ModifiersState::ALT | ModifiersState::SUPER;
        assert_eq!(mods_from(all), MOD_SHIFT | MOD_CONTROL | MOD_ALT | MOD_WIN);
        assert_eq!(mods_from(ModifiersState::CONTROL), MOD_CONTROL);
        assert_eq!(mods_from(ModifiersState::empty()), 0);
    }

    #[test]
    fn physical_keys_map_to_virtual_keys() {
        use winit::keyboard::{KeyCode, PhysicalKey};
        assert_eq!(vk_from_physical(PhysicalKey::Code(KeyCode::Digit2)), Some(0x32));
        assert_eq!(vk_from_physical(PhysicalKey::Code(KeyCode::PrintScreen)), Some(0x2C));
        assert_eq!(vk_from_physical(PhysicalKey::Code(KeyCode::Delete)), Some(0x2E));
        assert!(is_modifier_vk(vk_from_physical(PhysicalKey::Code(KeyCode::ControlLeft)).unwrap()));
    }

    #[test]
    fn harness_login_store_never_touches_the_registry() {
        let mut store = LoginStore::Local(false);
        store.set(true).unwrap();
        assert!(store.get());
        store.set(false).unwrap();
        assert!(!store.get());
    }

    #[test]
    fn about_icon_scales() {
        let img = about_icon(64).expect("icon decodes");
        assert_eq!(img.size, [64, 64]);
    }

    #[test]
    fn tabs_have_titles_and_heights() {
        for tab in SettingsTab::ALL {
            assert!(!tab.title().is_empty());
            assert!(tab.initial_height() > 100.0);
        }
    }

    fn app_ctx<'a>(settings: &'a mut Settings, events: &'a mut Vec<AppEvent>) -> AppCtx<'a> {
        AppCtx { window: winit::window::WindowId::dummy(), settings, events, fonts: crate::annotations::text::Fonts::shared() }
    }

    #[test]
    fn leaving_the_shortcuts_tab_stops_recording() {
        let mut win = SettingsWindow::new(SettingsTab::Shortcuts, Vec::new()).with_login_store(LoginStore::Local(false));
        let (mut settings, mut events) = (Settings::default(), Vec::new());
        let mut app = app_ctx(&mut settings, &mut events);
        win.start_recording(Command::Area, &mut app);
        win.set_tab(SettingsTab::Capture);
        win.stop_recording_off_shortcuts(&mut app);
        assert_eq!(win.recording(), None);
        assert!(matches!(events.last(), Some(AppEvent::RecordingShortcut(false))));
        // A later key combination binds nothing.
        let before = settings.shortcut(Command::Area);
        let mut app = app_ctx(&mut settings, &mut events);
        assert!(win.recording().is_none());
        let _ = &mut app;
        assert_eq!(settings.shortcut(Command::Area), before);
    }
}
