//! Notes what the pointer does while a recording that's to be polished is made ([`Track`]).

use crate::clock::{SECOND, Timeline};
use crate::pointer::{self, Seen};
use crate::track::{Click, Keys, Move, Track};
use drawer_shell::PixelRect;
use drawer_win::combos;
use drawer_win::shortcut::Shortcut;
use std::sync::{Arc, Mutex};

struct Notes {
    timeline: Timeline,
    area: PixelRect,
    track: Track,
    /// The last click isn't let go of yet.
    down: bool,
    /// Shortcuts of Screenmark's own.
    left_out: Vec<Shortcut>,
}

impl Notes {
    /// Milliseconds into the video; `None` during a pause.
    fn time(&self, at: i64) -> Option<f32> {
        self.timeline.position(at).map(|t| (t as f64 * 1000.0 / SECOND as f64) as f32)
    }

    fn see(&mut self, seen: Seen) {
        let place = |x: i32, y: i32| ((x - self.area.x) as f32, (y - self.area.y) as f32);
        match seen {
            Seen::Shape(shape) => self.track.shapes.push(shape),
            Seen::At { at, x, y, shape } => {
                let (px, py) = place(x, y);
                if let Some(t) = self.time(at) {
                    self.track.moved(Move(t, px, py, shape.map_or(-1, |s| s as i32)));
                }
            }
            Seen::Down { at, x, y } => {
                let (px, py) = place(x, y);
                if let Some(t) = self.time(at).filter(|_| self.area.contains(x, y)) {
                    self.track.clicks.push(Click(t, px, py, t));
                    self.down = true;
                }
            }
            Seen::Up { at } => {
                if std::mem::take(&mut self.down)
                    && let Some(t) = self.time(at)
                    && let Some(click) = self.track.clicks.last_mut()
                {
                    click.3 = t.max(click.0);
                }
            }
        }
    }

    fn press(&mut self, at: i64, shortcut: Shortcut) {
        if !self.left_out.contains(&shortcut)
            && let Some(t) = self.time(at)
        {
            self.track.keys.push(Keys(t, shortcut.display()));
        }
    }
}

pub struct Tracker {
    notes: Arc<Mutex<Notes>>,
    _pointer: pointer::Watcher,
    _keys: Option<combos::Watcher>,
}

impl Tracker {
    /// Starts watching. `start`: when the recording did. `keys`: note the shortcuts pressed too.
    pub fn start(area: PixelRect, scale: f32, start: i64, keys: bool, left_out: Vec<Shortcut>) -> Tracker {
        let notes = Arc::new(Mutex::new(new_notes(area, scale, start, left_out)));
        let (seen, pressed) = (notes.clone(), notes.clone());
        let _pointer = pointer::watch(true, move |s| {
            if let Ok(mut n) = seen.lock() {
                n.see(s);
            }
        });
        let watch = || {
            combos::watch(move |s| {
                if let Ok(mut n) = pressed.lock() {
                    n.press(crate::clock::now(), s);
                }
            })
        };
        Tracker { notes, _pointer, _keys: keys.then(watch).and_then(Result::ok) }
    }

    pub fn pause(&self, at: i64) {
        if let Ok(mut n) = self.notes.lock() {
            n.timeline.pause(at);
        }
    }

    pub fn resume(&self, at: i64) {
        if let Ok(mut n) = self.notes.lock() {
            n.timeline.resume(at);
        }
    }

    pub fn finish(self) -> Track {
        self.notes.lock().map(|mut n| std::mem::take(&mut n.track)).unwrap_or_default()
    }
}

fn new_notes(area: PixelRect, scale: f32, start: i64, left_out: Vec<Shortcut>) -> Notes {
    let track = Track { version: 1, width: area.w & !1, height: area.h & !1, scale, ..Default::default() };
    Notes { timeline: Timeline::new(start), area, track, down: false, left_out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_leave_out_pauses_and_places_are_in_the_video() {
        let ms = |t: i64| 1_000_000 + t * SECOND / 1000;
        let stop = crate::settings::DEFAULT_AREA;
        let mut n = new_notes(PixelRect { x: 100, y: 50, w: 640, h: 361 }, 1.25, ms(0), vec![stop]);
        n.see(Seen::At { at: ms(500), x: 110, y: 70, shape: Some(0) });
        n.see(Seen::Down { at: ms(600), x: 110, y: 70 });
        n.see(Seen::Up { at: ms(700) });
        n.see(Seen::Down { at: ms(800), x: 10, y: 10 });
        n.see(Seen::Up { at: ms(900) });
        n.timeline.pause(ms(1000));
        n.see(Seen::At { at: ms(1500), x: 0, y: 0, shape: Some(0) });
        n.press(ms(1500), Shortcut::new(0x43, drawer_win::shortcut::MOD_CONTROL));
        n.timeline.resume(ms(3000));
        n.see(Seen::At { at: ms(3100), x: 200, y: 150, shape: None });
        n.press(ms(3200), Shortcut::new(0x43, drawer_win::shortcut::MOD_CONTROL));
        n.press(ms(3300), stop);
        let t = n.track;
        assert_eq!((t.width, t.height), (640, 360));
        assert_eq!(t.moves, [Move(500.0, 10.0, 20.0, 0), Move(1100.0, 100.0, 100.0, -1)]);
        assert_eq!(t.clicks, [Click(600.0, 10.0, 20.0, 700.0)], "one outside isn't in the video");
        assert_eq!(t.keys, [Keys(1200.0, "Ctrl+C".into())], "nor what was pressed during a pause, or stops it");
    }
}
