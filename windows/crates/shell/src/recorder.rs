//! The shortcut recorder: while a Settings row is recording, the next key combination pressed
//! in the window becomes that row's shortcut. `T` names the row (Cropmark's commands,
//! Clipmark's history shortcut).
//!
//! Global shortcuts should be paused while recording (otherwise pressing one runs it instead
//! of recording it): [`Recorder::start`] and [`Recorder::stop`] say when that changes.

use drawer_win::shortcut::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, Shortcut};
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::ModifiersState;
use winit::platform::scancode::PhysicalKeyExtScancode;

/// What a key press means to the recorder.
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

/// Whether a modifier key's own press (not a shortcut's last key).
pub fn is_modifier_vk(vk: u16) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

pub fn mods_from(state: ModifiersState) -> u32 {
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
pub fn vk_from_physical(key: winit::keyboard::PhysicalKey) -> Option<u16> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VSC_TO_VK_EX, MapVirtualKeyW};
    let scancode = key.to_scancode()?;
    let vk = unsafe { MapVirtualKeyW(scancode, MAPVK_VSC_TO_VK_EX) };
    (vk != 0).then_some(vk as u16)
}

pub fn beep() {
    use windows::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows::Win32::UI::WindowsAndMessaging::MB_OK;
    unsafe {
        let _ = MessageBeep(MB_OK);
    }
}

/// What the recorder made of a window event.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Recorded<T> {
    /// Not for the recorder: let egui have it.
    Pass,
    /// Swallowed while recording (a modifier, a repeat, a key release).
    Consumed,
    /// Recording `T` ended with this.
    Done(T, RecorderResult),
}

/// Which row is recording, and the modifiers held down.
#[derive(Clone, Copy, Debug)]
pub struct Recorder<T> {
    recording: Option<T>,
    mods: u32,
}

impl<T> Default for Recorder<T> {
    fn default() -> Self {
        Recorder { recording: None, mods: 0 }
    }
}

impl<T: Copy + PartialEq> Recorder<T> {
    pub fn recording(&self) -> Option<T> {
        self.recording
    }

    pub fn is_recording(&self, row: T) -> bool {
        self.recording == Some(row)
    }

    /// Starts recording `row`. True when nothing was recording before (pause the global
    /// shortcuts now).
    pub fn start(&mut self, row: T) -> bool {
        self.recording.replace(row).is_none()
    }

    /// Stops recording. True when something was (bring the global shortcuts back now).
    pub fn stop(&mut self) -> bool {
        self.recording.take().is_some()
    }

    /// Sees every window event. While recording, key presses are swallowed and the first
    /// usable one (or Esc, Delete or Backspace) ends the recording; a rejected one beeps.
    pub fn event(&mut self, event: &WindowEvent) -> Recorded<T> {
        match event {
            WindowEvent::ModifiersChanged(m) => {
                self.mods = mods_from(m.state());
                Recorded::Pass
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let Some(row) = self.recording else { return Recorded::Pass };
                let Some(vk) = vk_from_physical(event.physical_key) else { return Recorded::Consumed };
                if event.repeat || is_modifier_vk(vk) {
                    return Recorded::Consumed;
                }
                // Print Screen is delivered on release (Windows may act on the press).
                let wanted = if vk == 0x2C { ElementState::Released } else { ElementState::Pressed };
                if event.state != wanted {
                    return Recorded::Consumed;
                }
                match recorder_key(vk, self.mods) {
                    RecorderResult::Reject => {
                        beep();
                        Recorded::Consumed
                    }
                    result => {
                        self.recording = None;
                        Recorded::Done(row, result)
                    }
                }
            }
            _ => Recorded::Pass,
        }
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
    fn start_and_stop_say_when_to_pause_shortcuts() {
        let mut r = Recorder::default();
        assert!(r.start('a'), "the first row to record pauses the shortcuts");
        assert!(!r.start('b'), "switching rows keeps them paused");
        assert!(r.is_recording('b') && !r.is_recording('a'));
        assert!(r.stop());
        assert!(!r.stop(), "nothing to bring back twice");
        assert_eq!(r.recording(), None);
    }
}
