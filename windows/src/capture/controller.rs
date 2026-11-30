//! Decisions the capture flow makes, kept free of Windows calls so they can be tested.

use super::screen::MonitorInfo;
use crate::PixelRect;
use crate::settings::AfterCapture;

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
}
