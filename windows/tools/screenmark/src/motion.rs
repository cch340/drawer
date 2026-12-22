//! How a polished recording moves: the pointer's smoothed path, and the zooming in and out. All
//! of it is worked out before anything is drawn, so a moment looks the same however it's reached.

use crate::track::{Click, Move, Track};

/// Steps a second that paths are worked out at.
const RATE: f32 = 60.0;
/// How long zooming in or out takes, in milliseconds.
const EASE: f32 = 650.0;
/// A zoom starts this long before its first click and stays this long after its last.
const BEFORE: f32 = 700.0;
const AFTER: f32 = 1700.0;
/// Clicks closer than this share a zoom.
const SHARED: f32 = 3000.0;
pub const AUTOMATIC: f32 = 1.8;

/// A stretch that's zoomed in, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    pub from: f32,
    pub to: f32,
    pub scale: f32,
}

/// Zooms for a recording: around its clicks.
pub fn automatic(clicks: &[Click], length: f32) -> Vec<Zoom> {
    let mut zooms: Vec<Zoom> = Vec::new();
    for click in clicks {
        let (from, to) = ((click.0 - BEFORE).max(0.0), (click.0.max(click.3) + AFTER).min(length));
        match zooms.last_mut() {
            Some(last) if from - last.to < SHARED - BEFORE => last.to = to.max(last.to),
            _ => zooms.push(Zoom { from, to, scale: AUTOMATIC }),
        }
    }
    zooms
}

/// The part of the video that's shown at a moment: its middle, and how much bigger it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

/// The pointer at a moment. `shape`: its number in the track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub x: f32,
    pub y: f32,
    pub shape: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Motion {
    size: (f32, f32),
    pointer: Vec<(f32, f32)>,
    shapes: Vec<(f32, i32)>,
    views: Vec<View>,
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much bigger it is at `t`.
fn scale_at(zooms: &[Zoom], t: f32) -> f32 {
    zooms
        .iter()
        .map(|z| {
            let ease = EASE.min((z.to - z.from) / 2.0).max(1.0);
            let inside = smoothstep((t - z.from) / ease).min(smoothstep((z.to - t) / ease));
            1.0 + (z.scale - 1.0) * inside
        })
        .fold(1.0, f32::max)
}

/// Where the pointer really was.
fn raw_at(moves: &[Move], t: f32) -> (f32, f32) {
    let after = moves.partition_point(|m| m.0 <= t);
    match (after.checked_sub(1).map(|i| moves[i]), moves.get(after)) {
        (Some(a), Some(b)) => {
            let f = ((t - a.0) / (b.0 - a.0).max(0.001)).clamp(0.0, 1.0);
            (a.1 + (b.1 - a.1) * f, a.2 + (b.2 - a.2) * f)
        }
        (Some(m), None) => (m.1, m.2),
        (None, Some(m)) => (m.1, m.2),
        (None, None) => (0.0, 0.0),
    }
}

/// `path` averaged over `reach` steps each way, nearer ones counting more. It lags neither way.
fn averaged(path: &[(f32, f32)], reach: usize) -> Vec<(f32, f32)> {
    let last = path.len().saturating_sub(1);
    (0..path.len())
        .map(|i| {
            let (mut x, mut y, mut all) = (0.0, 0.0, 0.0);
            for k in 0..=2 * reach {
                let weight = (reach + 1 - k.abs_diff(reach)) as f32;
                let p = path[(i + k).saturating_sub(reach).min(last)];
                (x, y, all) = (x + p.0 * weight, y + p.1 * weight, all + weight);
            }
            (x / all, y / all)
        })
        .collect()
}

impl Motion {
    pub fn new(track: Option<&Track>, size: (u32, u32), length: f32, zooms: &[Zoom], smooth: bool) -> Motion {
        let size = (size.0 as f32, size.1 as f32);
        let steps = (length / 1000.0 * RATE).ceil() as usize + 1;
        let time = |i: usize| i as f32 * 1000.0 / RATE;
        let raw: Vec<(f32, f32)> = track.map_or(Vec::new(), |t| if t.moves.is_empty() { Vec::new() } else { (0..steps).map(|i| raw_at(&t.moves, time(i))).collect() });
        let mut pointer = if smooth { averaged(&raw, 7) } else { raw.clone() };
        if let Some(track) = track.filter(|_| smooth) {
            // A click has to be on the thing that was clicked.
            for (i, p) in pointer.iter_mut().enumerate() {
                let near = track.clicks.iter().map(|c| if time(i) < c.0 { c.0 - time(i) } else { (time(i) - c.3).max(0.0) }).fold(f32::MAX, f32::min);
                let real = 1.0 - smoothstep(near / 150.0);
                *p = (p.0 + (raw[i].0 - p.0) * real, p.1 + (raw[i].1 - p.1) * real);
            }
        }
        // The camera follows the pointer from well behind and ahead, so it glides.
        let middle = (size.0 / 2.0, size.1 / 2.0);
        let followed = averaged(&averaged(&raw, 30), 30);
        let views = (0..steps)
            .map(|i| {
                let scale = scale_at(zooms, time(i));
                let (x, y) = followed.get(i).copied().unwrap_or(middle);
                let half = (size.0 / scale / 2.0, size.1 / scale / 2.0);
                // Never past the video's edges, which also brings it to the middle at 1.
                View { x: x.clamp(half.0, size.0 - half.0), y: y.clamp(half.1, size.1 - half.1), scale }
            })
            .collect();
        let shapes = track.map_or(Vec::new(), |t| t.moves.iter().map(|m| (m.0, m.3)).collect());
        Motion { size, pointer, shapes, views }
    }

    fn step(t: f32, count: usize) -> (usize, usize, f32) {
        let at = (t / 1000.0 * RATE).clamp(0.0, count.saturating_sub(1) as f32);
        let i = at as usize;
        (i, (i + 1).min(count.saturating_sub(1)), at.fract())
    }

    pub fn view(&self, t: f32) -> View {
        if self.views.is_empty() {
            return View { x: self.size.0 / 2.0, y: self.size.1 / 2.0, scale: 1.0 };
        }
        let (a, b, f) = Self::step(t, self.views.len());
        let (a, b) = (self.views[a], self.views[b]);
        View { x: a.x + (b.x - a.x) * f, y: a.y + (b.y - a.y) * f, scale: a.scale + (b.scale - a.scale) * f }
    }

    pub fn pointer(&self, t: f32) -> Option<Pointer> {
        let shape = self.shapes.partition_point(|(at, _)| *at <= t).checked_sub(1).map_or(-1, |i| self.shapes[i].1);
        let shape = usize::try_from(shape).ok()?;
        let (a, b, f) = Self::step(t, self.pointer.len());
        let (a, b) = (*self.pointer.get(a)?, *self.pointer.get(b)?);
        Some(Pointer { x: a.0 + (b.0 - a.0) * f, y: a.1 + (b.1 - a.1) * f, shape })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(clicks: Vec<Click>) -> Track {
        // Across the screen with a shaky hand, 120 looks a second for ten seconds.
        let moves = (0..1200).map(|i| Move(i as f32 * 1000.0 / 120.0, 100.0 + i as f32, 300.0 + if i % 2 == 0 { 4.0 } else { -4.0 }, 0)).collect();
        Track { version: 1, width: 1600, height: 900, scale: 1.0, moves, clicks, ..Default::default() }
    }

    #[test]
    fn clicks_close_together_share_a_zoom() {
        let zooms = automatic(&[Click(2000.0, 0.0, 0.0, 2100.0), Click(4000.0, 0.0, 0.0, 4100.0), Click(20_000.0, 0.0, 0.0, 20_100.0)], 21_000.0);
        assert_eq!(zooms.len(), 2, "{zooms:?}");
        assert_eq!((zooms[0].from, zooms[0].to), (1300.0, 5800.0));
        assert_eq!(zooms[1].to, 21_000.0, "never past the end");
        assert!(automatic(&[], 1000.0).is_empty());
    }

    #[test]
    fn a_shaky_pointer_is_steadied_but_a_click_stays_where_it_was() {
        let click = Click(5000.0, 700.0, 304.0, 5000.0);
        let m = Motion::new(Some(&track(vec![click])), (1600, 900), 10_000.0, &[], true);
        let shake = |from: usize| (from..from + 60).map(|i| (m.pointer(i as f32 * 1000.0 / 60.0).unwrap().y - 300.0).abs()).fold(0.0, f32::max);
        assert!(shake(60) < 4.1 && shake(480) < 4.1);
        let p = m.pointer(5000.0).unwrap();
        assert!((p.x - 700.0).abs() < 1.5 && (p.y - 304.0).abs() < 1.5, "{p:?}");
        assert!((m.pointer(2000.0).unwrap().x - 340.0).abs() < 2.0, "it doesn't lag");
    }

    #[test]
    fn the_view_eases_in_and_out_and_stays_inside() {
        let zooms = [Zoom { from: 2000.0, to: 6000.0, scale: 2.0 }];
        let m = Motion::new(Some(&track(Vec::new())), (1600, 900), 10_000.0, &zooms, true);
        assert_eq!(m.view(0.0), View { x: 800.0, y: 450.0, scale: 1.0 });
        assert_eq!(m.view(4000.0).scale, 2.0);
        assert_eq!(m.view(9900.0).scale, 1.0);
        let mut last = m.view(0.0);
        for i in 0..1000 {
            let v = m.view(i as f32 * 10.0);
            let (w, h) = (800.0 / v.scale, 450.0 / v.scale);
            assert!(v.x >= w - 0.1 && v.x <= 1600.0 - w + 0.1 && v.y >= h - 0.1 && v.y <= 900.0 - h + 0.1, "{v:?}");
            assert!((v.x - last.x).abs() < 25.0 && (v.scale - last.scale).abs() < 0.05, "no jumps: {last:?} to {v:?}");
            last = v;
        }
    }

    #[test]
    fn no_track_means_no_pointer_and_the_whole_picture() {
        let m = Motion::new(None, (640, 480), 5000.0, &[], true);
        assert_eq!(m.pointer(1000.0), None);
        assert_eq!(m.view(1000.0), View { x: 320.0, y: 240.0, scale: 1.0 });
        let hidden = Track { moves: vec![Move(0.0, 5.0, 5.0, -1)], ..track(Vec::new()) };
        assert_eq!(Motion::new(Some(&hidden), (640, 480), 5000.0, &[], true).pointer(10.0), None);
    }
}
