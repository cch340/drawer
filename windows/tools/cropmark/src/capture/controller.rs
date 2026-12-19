//! Decisions the capture flow makes, kept free of Windows calls so they can be tested.

use super::screen::MonitorInfo;
use crate::PixelRect;
use crate::settings::AfterCapture;
use std::time::Duration;

/// The last selected area: which monitor (by device name and size) and where on it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LastArea {
    pub device: String,
    pub monitor_size: (u32, u32),
    /// In that monitor's own pixels.
    pub rect: PixelRect,
}

/// The monitor index and rect to capture again, or `None` when that monitor is gone or has
/// changed resolution (then Capture Last Area falls back to Capture Area).
pub fn last_area_target(last: &LastArea, monitors: &[MonitorInfo]) -> Option<(usize, PixelRect)> {
    let index = monitors
        .iter()
        .position(|m| m.device == last.device && (m.rect.w, m.rect.h) == last.monitor_size)?;
    Some((index, last.rect))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Delivery {
    pub editor: bool,
    pub copy: bool,
    pub save: bool,
    pub pin: bool,
}

pub fn delivery_for(a: AfterCapture) -> Delivery {
    Delivery {
        editor: a == AfterCapture::Editor,
        copy: matches!(a, AfterCapture::Copy | AfterCapture::CopyAndSave),
        save: matches!(a, AfterCapture::Save | AfterCapture::CopyAndSave),
        pin: a == AfterCapture::Pin,
    }
}

/// A capture start is ignored while any of these is in progress.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Busy {
    pub overlay: bool,
    pub scrolling: bool,
    pub countdown: bool,
}

impl Busy {
    pub fn any(&self) -> bool {
        self.overlay || self.scrolling || self.countdown
    }
}

/// How long the selection overlay may take to show before the capture is given up.
pub const OVERLAY_SHOW_LIMIT: Duration = Duration::from_secs(2);

/// What to do about a selection overlay that's opening.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OverlayWatch {
    /// Every monitor's overlay is showing: nothing more to watch.
    Shown,
    /// Not all yet: look again after this long.
    Wait(Duration),
    /// No overlay window opened, or they didn't all show in time: cancel the capture (so
    /// captures aren't ignored as busy from then on) and say so.
    GiveUp,
}

/// The overlay watchdog: `opened` windows, of which `shown` are showing, `elapsed` after the
/// capture started.
pub fn overlay_watch(opened: usize, shown: usize, elapsed: Duration) -> OverlayWatch {
    if opened == 0 {
        OverlayWatch::GiveUp
    } else if shown >= opened {
        OverlayWatch::Shown
    } else if elapsed >= OVERLAY_SHOW_LIMIT {
        OverlayWatch::GiveUp
    } else {
        OverlayWatch::Wait(OVERLAY_SHOW_LIMIT - elapsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(device: &str, w: u32, h: u32) -> MonitorInfo {
        let rect = PixelRect { x: 0, y: 0, w, h };
        MonitorInfo { handle: 1, device: device.into(), rect, work: rect, scale: 1.0 }
    }

    #[test]
    fn last_area_falls_back_when_monitor_changes() {
        let la = LastArea { device: "\\\\.\\DISPLAY1".into(), monitor_size: (2560, 1440), rect: PixelRect { x: 10, y: 10, w: 100, h: 100 } };
        assert_eq!(last_area_target(&la, &[mon("\\\\.\\DISPLAY1", 2560, 1440)]), Some((0, la.rect)));
        assert!(last_area_target(&la, &[mon("\\\\.\\DISPLAY1", 1920, 1080)]).is_none());
        assert!(last_area_target(&la, &[mon("\\\\.\\DISPLAY2", 2560, 1440)]).is_none());
    }

    #[test]
    fn delivery_matches_setting() {
        let d = delivery_for(AfterCapture::CopyAndSave);
        assert!(d.copy && d.save && !d.editor && !d.pin);
        assert_eq!(delivery_for(AfterCapture::Editor), Delivery { editor: true, copy: false, save: false, pin: false });
        assert!(delivery_for(AfterCapture::Pin).pin);
    }

    #[test]
    fn start_ignored_while_busy() {
        assert!(Busy { overlay: true, scrolling: false, countdown: false }.any());
        assert!(Busy { overlay: false, scrolling: false, countdown: true }.any());
        assert!(!Busy::default().any());
    }

    /// Final review I3: an overlay that never shows (a lost graphics device, or no window
    /// could be opened) used to leave Cropmark busy, ignoring every capture, with no message.
    #[test]
    fn an_overlay_that_does_not_show_is_given_up() {
        let ms = Duration::from_millis;
        assert_eq!(overlay_watch(0, 0, ms(0)), OverlayWatch::GiveUp, "no window opened: at once");
        assert_eq!(overlay_watch(2, 0, ms(0)), OverlayWatch::Wait(ms(2000)));
        assert_eq!(overlay_watch(2, 1, ms(1500)), OverlayWatch::Wait(ms(500)));
        assert_eq!(overlay_watch(2, 1, ms(2000)), OverlayWatch::GiveUp, "every monitor's overlay must show");
        assert_eq!(overlay_watch(2, 0, ms(9000)), OverlayWatch::GiveUp);
    }

    #[test]
    fn an_overlay_that_shows_is_left_alone() {
        assert_eq!(overlay_watch(2, 2, Duration::from_millis(150)), OverlayWatch::Shown);
        // However long the user then takes to select.
        assert_eq!(overlay_watch(1, 1, Duration::from_secs(60)), OverlayWatch::Shown);
    }
}
