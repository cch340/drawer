//! Draws a frame of the edited video: the recording on its background, zoomed, with the pointer,
//! click rings and shortcuts. The preview and the exported file both come from here, so they look
//! the same. It's drawn by the processor, a band of rows on each core.

use crate::effects::{badge_picture, ring_picture, rounded};
use crate::motion::{Motion, Zoom};
use crate::track::{Track, from_hex};
use image::RgbaImage;
use std::sync::Arc;
use tiny_skia::{FillRule, GradientStop, LinearGradient, Paint, Pixmap, Point, Rect, SpreadMode, Transform};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    /// The recording's own.
    Same,
    Wide,
    Square,
    Tall,
}

impl Shape {
    pub const ALL: [Shape; 4] = [Shape::Same, Shape::Wide, Shape::Square, Shape::Tall];

    pub fn title(self) -> &'static str {
        match self {
            Shape::Same => "Original",
            Shape::Wide => "16:9",
            Shape::Square => "Square",
            Shape::Tall => "Vertical",
        }
    }

    /// The video's size for a recording of `size`.
    pub fn size(self, size: (u32, u32)) -> (u32, u32) {
        match self {
            Shape::Same => size,
            Shape::Wide => {
                let w = size.0.max(size.1 * 16 / 9).clamp(1280, 2560);
                (w & !1, (w * 9 / 16) & !1)
            }
            Shape::Square => (1080, 1080),
            Shape::Tall => (1080, 1920),
        }
    }
}

/// The backgrounds: two colors, from the top left to the bottom right.
pub const BACKGROUNDS: [(&str, [u8; 3], [u8; 3]); 8] = [
    ("Magenta", [0xE0, 0x21, 0x8A], [0x6A, 0x1B, 0x9A]),
    ("Ocean", [0x2E, 0x8B, 0xE8], [0x15, 0x3E, 0x90]),
    ("Mint", [0x3F, 0xC4, 0xA0], [0x12, 0x6E, 0x82]),
    ("Sunset", [0xFF, 0x9A, 0x56], [0xD9, 0x3A, 0x6B]),
    ("Slate", [0x5B, 0x67, 0x7A], [0x25, 0x2C, 0x38]),
    ("Light", [0xF4, 0xF5, 0xF7], [0xD8, 0xDC, 0xE3]),
    ("Black", [0x10, 0x10, 0x12], [0x10, 0x10, 0x12]),
    ("White", [0xFF, 0xFF, 0xFF], [0xFF, 0xFF, 0xFF]),
];

/// What the person chose in the editor.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub shape: Shape,
    /// An index into [`BACKGROUNDS`]; `None` for none (then there's no padding either).
    pub background: Option<usize>,
    /// The gap around the recording, as part of the video's shorter side.
    pub padding: f32,
    /// How much bigger the pointer is than it was.
    pub pointer: f32,
    pub smooth: bool,
    pub clicks: bool,
    pub keys: bool,
    pub zooms: Vec<Zoom>,
}

impl Default for Look {
    fn default() -> Self {
        Look { shape: Shape::Same, background: None, padding: 0.06, pointer: 1.5, smooth: true, clicks: true, keys: false, zooms: Vec::new() }
    }
}

impl Look {
    /// Whether the video comes out as it was recorded.
    pub fn is_plain(&self, track: bool) -> bool {
        self.shape == Shape::Same && self.background.is_none() && !track
    }
}

/// Everything about a look that doesn't change from frame to frame, at one size.
pub struct Scene {
    /// The size it's drawn at.
    pub size: (u32, u32),
    recording: (u32, u32),
    look: Look,
    track: Option<Arc<Track>>,
    motion: Motion,
    shapes: Vec<Option<RgbaImage>>,
    /// The background with the recording's shadow; `None` when the recording covers it all.
    behind: Option<Pixmap>,
    /// Where the recording goes, and how round its corners are.
    place: Rect,
    corner: f32,
    /// Pixels drawn for each point of a video at 100%, at 1080 high.
    unit: f32,
}

impl Scene {
    /// `recording`: its size. `length`: in milliseconds. `max`: draw it no bigger than this.
    pub fn new(look: Look, track: Option<Arc<Track>>, recording: (u32, u32), length: f32, max: (u32, u32)) -> Scene {
        let size = crate::reader::fit_inside(look.shape.size(recording), max);
        let (w, h) = (size.0 as f32, size.1 as f32);
        let framed = look.background.is_some() || look.shape != Shape::Same;
        let pad = if look.background.is_some() { look.padding * w.min(h) } else { 0.0 };
        let scale = ((w - 2.0 * pad) / recording.0 as f32).min((h - 2.0 * pad) / recording.1 as f32);
        // On whole pixels, so an unscaled recording stays sharp.
        let (rw, rh) = ((recording.0 as f32 * scale).round().min(w), (recording.1 as f32 * scale).round().min(h));
        let place = Rect::from_xywh(((w - rw) / 2.0).round(), ((h - rh) / 2.0).round(), rw.max(1.0), rh.max(1.0)).expect("it has a size");
        let corner = if pad > 0.0 { 0.018 * w.min(h) } else { 0.0 };
        let covered = !framed || (rw >= w && rh >= h);
        let behind = (!covered).then(|| background(size, look.background, (pad > 0.0).then_some((place, corner)))).flatten();
        let shapes = track.as_ref().map_or(Vec::new(), |t| t.shapes.iter().map(|s| Some(image::load_from_memory(&from_hex(&s.png)?).ok()?.to_rgba8())).collect());
        let motion = Motion::new(track.as_deref(), recording, length, &look.zooms, look.smooth);
        Scene { size, recording, look, track, motion, shapes, behind, place, corner, unit: w.min(h) / 1080.0 }
    }

    /// The frame at `t` milliseconds into the recording. `picture`: the recording's own, at any size.
    pub fn draw(&self, picture: &RgbaImage, t: f32) -> RgbaImage {
        let (w, h) = self.size;
        let mut out = match &self.behind {
            // Nothing in it is see-through.
            Some(b) => RgbaImage::from_raw(w, h, b.data().to_vec()).expect("the same size"),
            None => RgbaImage::new(w, h),
        };
        let view = self.motion.view(t);
        // From a point in the video to the picture's pixels.
        let per = (picture.width() as f32 / self.recording.0 as f32, picture.height() as f32 / self.recording.1 as f32);
        let zoom = self.place.width() / self.recording.0 as f32 * view.scale;
        let left = view.x - self.place.width() / 2.0 / zoom;
        let top = view.y - self.place.height() / 2.0 / zoom;
        let (px, py) = (per.0 / zoom, per.1 / zoom);
        let origin = (left * per.0, top * per.1);
        let place = self.place;
        let plain = (px - 1.0).abs() < 1e-4 && (py - 1.0).abs() < 1e-4 && origin.0.abs() < 1e-3 && origin.1.abs() < 1e-3;
        // Several points across each pixel when the picture shrinks, or thin lines and small text
        // would break up.
        let step = px.max(py);
        let n = if step <= 1.4 { 1 } else if step <= 2.2 { 2 } else { 4 };
        let (from, to) = (place.left() as usize, (place.right() as usize).min(w as usize));
        let columns = points(origin.0, px, to - from, n, picture.width());
        let lines = points(origin.1, py, place.height() as usize, n, picture.height());
        let pixels = picture.as_chunks::<4>().0;
        let wide = picture.width() as usize;
        each_band(&mut out, |y, row| {
            let Some(dy) = y.checked_sub(place.top() as usize).filter(|dy| *dy < place.height() as usize) else { return };
            let row = &mut row[from..to];
            // The corners' pixels let some of the background through.
            let r = self.corner;
            let edge = if (dy as f32) < r || dy as f32 + 1.0 > place.height() - r { r.ceil() as usize } else { 0 };
            let behind: Vec<[u8; 4]> = if edge > 0 { row.to_vec() } else { Vec::new() };
            if plain && dy < picture.height() as usize {
                let line = &pixels[dy * wide..(dy + 1) * wide];
                let long = row.len().min(wide);
                row[..long].copy_from_slice(&line[..long]);
            } else {
                shrink_or_grow(pixels, wide, &columns, &lines[dy * n..(dy + 1) * n], n, row);
            }
            let long = row.len();
            for dx in (0..edge.min(long)).chain(long.saturating_sub(edge).max(edge.min(long))..long) {
                let cover = inside_corner(dx as f32 + 0.5, dy as f32 + 0.5, place.width(), place.height(), r);
                if cover < 1.0 {
                    row[dx] = std::array::from_fn(|i| (row[dx][i] as f32 * cover + behind[dx][i] as f32 * (1.0 - cover)).round() as u8);
                }
            }
        });

        let to_out = |x: f32, y: f32| (place.left() + (x - left) * zoom, place.top() + (y - top) * zoom);
        let Some(track) = &self.track else { return out };
        // Big enough to see at any size, and bigger while zoomed.
        let drawn = zoom * track.scale.max(1.0);
        if self.look.clicks {
            for click in track.clicks.iter().filter(|c| t >= c.0 && t < c.3 + 450.0) {
                let fade = ((t - click.3) / 450.0).clamp(0.0, 1.0);
                if let Some(ring) = ring_picture(((t - click.0) / 120.0).min(1.0), fade, drawn, drawer_shell::theme::accent()) {
                    let (x, y) = to_out(click.1, click.2);
                    blend(&mut out, &ring, (x - ring.width() as f32 / 2.0, y - ring.height() as f32 / 2.0), 1.0, Some(place));
                }
            }
        }
        if let Some(p) = self.motion.pointer(t)
            && let (Some(Some(picture)), Some(shape)) = (self.shapes.get(p.shape), track.shapes.get(p.shape))
        {
            let size = shape.width / picture.width() as f32 * self.look.pointer * zoom;
            let (x, y) = to_out(p.x, p.y);
            stamp(&mut out, picture, (x - shape.hotspot.0 * size, y - shape.hotspot.1 * size), size, place);
        }
        if self.look.keys
            && let Some((i, keys)) = track.keys.iter().enumerate().rev().find(|(_, k)| k.0 <= t)
            && t - keys.0 < 1600.0
        {
            let times = track.keys[..=i].iter().rev().zip(track.keys[..=i].iter().rev().skip(1)).take_while(|(a, b)| a.1 == b.1 && a.0 - b.0 < 1600.0).count() as u32 + 1;
            if let Some(badge) = badge_picture(&keys.1, times, 1.5 * self.unit) {
                let at = ((w as f32 - badge.width() as f32) / 2.0, h as f32 - badge.height() as f32 - 40.0 * self.unit);
                blend(&mut out, &badge, at, ((1600.0 - (t - keys.0)) / 250.0).min(1.0), None);
            }
        }
        out
    }
}

/// Runs `draw` on every row, spread over the processor's cores.
pub(crate) fn each_band(image: &mut RgbaImage, draw: impl Fn(usize, &mut [[u8; 4]]) + Sync) {
    let w = image.width() as usize;
    let rows = image.height() as usize;
    let threads = if w * rows < 100_000 { 1 } else { std::thread::available_parallelism().map_or(4, |n| n.get()).min(8) };
    let band = rows.div_ceil(threads);
    let pixels = image.as_chunks_mut::<4>().0;
    std::thread::scope(|s| {
        for (i, part) in pixels.chunks_mut(band * w).enumerate() {
            let draw = &draw;
            let mut work = move || {
                for (y, row) in part.chunks_mut(w).enumerate() {
                    draw(i * band + y, row);
                }
            };
            if threads == 1 { work() } else { drop(s.spawn(work)) }
        }
    });
}

/// How much of a pixel is inside a rounded rectangle's corners.
fn inside_corner(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (dx, dy) = ((r - x).max(x - (w - r)), (r - y).max(y - (h - r)));
    if dx <= 0.0 || dy <= 0.0 { 1.0 } else { (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0) }
}

/// A point between two pixels: which two, and how far it is to the second, of 256.
struct Between {
    a: u32,
    b: u32,
    part: u64,
}

/// Where `count` pixels, `n` points across each, fall along a picture `long` pixels long.
fn points(origin: f32, step: f32, count: usize, n: usize, long: u32) -> Vec<Between> {
    (0..count * n)
        .map(|i| {
            let off = if n == 1 { 0.5 } else { ((i % n) as f32 + 0.5) / n as f32 };
            let at = (origin + ((i / n) as f32 + off) * step - 0.5).clamp(0.0, long as f32 - 1.0);
            Between { a: at as u32, b: (at as u32 + 1).min(long - 1), part: (at.fract() * 256.0).round() as u64 }
        })
        .collect()
}

/// A pixel's four colors with room between them, so one multiplication does all of them.
fn apart(p: [u8; 4]) -> u64 {
    let p = u32::from_le_bytes(p) as u64;
    let p = (p | p << 16) & 0x0000_FFFF_0000_FFFF;
    (p | p << 8) & 0x00FF_00FF_00FF_00FF
}

fn together(p: u64) -> [u8; 4] {
    let p = (p | p >> 8) & 0x0000_FFFF_0000_FFFF;
    ((p | p >> 16) as u32).to_le_bytes()
}

/// One row of the picture at another size. `lines`: the `n` lines of points that make it.
fn shrink_or_grow(pixels: &[[u8; 4]], wide: usize, columns: &[Between], lines: &[Between], n: usize, row: &mut [[u8; 4]]) {
    const HALF: u64 = 0x0080_0080_0080_0080;
    const LOW: u64 = 0x00FF_00FF_00FF_00FF;
    let point = |upper: &[[u8; 4]], lower: &[[u8; 4]], c: &Between, down: u64| {
        // Four parts that make 256 together, so no color can spill into the next.
        let d = (c.part * down) >> 8;
        let (b, c_) = (c.part - d, down - d);
        let a = 256 + d - c.part - down;
        let (l, r) = (c.a as usize, c.b as usize);
        ((apart(upper[l]) * a + apart(upper[r]) * b + apart(lower[l]) * c_ + apart(lower[r]) * d + HALF) >> 8) & LOW
    };
    let line = |l: &Between| (&pixels[l.a as usize * wide..][..wide], &pixels[l.b as usize * wide..][..wide], l.part);
    if n == 1 {
        let (upper, lower, down) = line(&lines[0]);
        for (out, c) in row.iter_mut().zip(columns) {
            *out = together(point(upper, lower, c, down));
        }
        return;
    }
    let lines: Vec<_> = lines.iter().map(line).collect();
    let bits = if n == 2 { 2 } else { 4 };
    let half = 0x0001_0001_0001_0001u64 << (bits - 1);
    for (out, across) in row.iter_mut().zip(columns.chunks(n)) {
        let sum: u64 = lines.iter().map(|(upper, lower, down)| across.iter().map(|c| point(upper, lower, c, *down)).sum::<u64>()).sum();
        *out = together(((sum + half) >> bits) & LOW);
    }
}

/// Lays `top` (premultiplied) over `out` at whole pixels, `within` a rect.
fn blend(out: &mut RgbaImage, top: &Pixmap, at: (f32, f32), opacity: f32, within: Option<Rect>) {
    let (w, h) = (out.width() as i32, out.height() as i32);
    let (ax, ay) = (at.0.round() as i32, at.1.round() as i32);
    let (l, t, r, b) = within.map_or((0, 0, w, h), |c| (c.left() as i32, c.top() as i32, c.right() as i32, c.bottom() as i32));
    for y in ay.max(t).max(0)..(ay + top.height() as i32).min(b).min(h) {
        for x in ax.max(l).max(0)..(ax + top.width() as i32).min(r).min(w) {
            let p = top.pixels()[((y - ay) * top.width() as i32 + x - ax) as usize];
            let keep = 1.0 - p.alpha() as f32 / 255.0 * opacity;
            let under = out.get_pixel_mut(x as u32, y as u32);
            for (u, o) in under.0.iter_mut().zip([p.red(), p.green(), p.blue(), 255]).take(3) {
                *u = (o as f32 * opacity + *u as f32 * keep).round().min(255.0) as u8;
            }
        }
    }
}

/// Draws `picture` (not premultiplied) with its top left at `at`, `scale` times its size.
fn stamp(out: &mut RgbaImage, picture: &RgbaImage, at: (f32, f32), scale: f32, within: Rect) {
    let (w, h) = (picture.width() as f32 * scale, picture.height() as f32 * scale);
    let (l, t) = (at.0.floor().max(within.left()).max(0.0), at.1.floor().max(within.top()).max(0.0));
    let (r, b) = ((at.0 + w).ceil().min(within.right()).min(out.width() as f32), (at.1 + h).ceil().min(within.bottom()).min(out.height() as f32));
    let step = 1.0 / scale;
    let n = (step.ceil() as i32).clamp(2, 5);
    for y in t as i32..b as i32 {
        for x in l as i32..r as i32 {
            let (mut color, mut alpha) = ([0.0f32; 3], 0.0f32);
            for j in 0..n {
                for i in 0..n {
                    let px = (x as f32 + (i as f32 + 0.5) / n as f32 - at.0) * step;
                    let py = (y as f32 + (j as f32 + 0.5) / n as f32 - at.1) * step;
                    if px < 0.0 || py < 0.0 || px >= picture.width() as f32 || py >= picture.height() as f32 {
                        continue;
                    }
                    let p = picture.get_pixel(px as u32, py as u32).0;
                    let a = p[3] as f32 / 255.0;
                    alpha += a;
                    color = std::array::from_fn(|k| color[k] + p[k] as f32 * a);
                }
            }
            let all = (n * n) as f32;
            if alpha > 0.0 {
                let under = out.get_pixel_mut(x as u32, y as u32);
                for (u, c) in under.0.iter_mut().zip(color) {
                    *u = (c / all + *u as f32 * (1.0 - alpha / all)).round().min(255.0) as u8;
                }
            }
        }
    }
}

/// The background, with a soft shadow under `card` (a place and its corners).
fn background(size: (u32, u32), colors: Option<usize>, card: Option<(Rect, f32)>) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(size.0, size.1)?;
    let (w, h) = (size.0 as f32, size.1 as f32);
    let (_, from, to) = colors.and_then(|i| BACKGROUNDS.get(i)).copied().unwrap_or(("", [0; 3], [0; 3]));
    let color = |c: [u8; 3]| tiny_skia::Color::from_rgba8(c[0], c[1], c[2], 255);
    let shader = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(w, h),
        vec![GradientStop::new(0.0, color(from)), GradientStop::new(1.0, color(to))],
        SpreadMode::Pad,
        Transform::identity(),
    )?;
    pixmap.fill_rect(Rect::from_xywh(0.0, 0.0, w, h)?, &Paint { shader, ..Default::default() }, Transform::identity(), None);
    if let Some((r, corner)) = card {
        // Many faint layers, each a little bigger, make a soft edge.
        let reach = 0.03 * w.min(h);
        let layers = 14;
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color_rgba8(0, 0, 0, 7);
        for i in 0..layers {
            let grow = reach * (i as f32 / layers as f32);
            let layer = Rect::from_ltrb(r.left() - grow, r.top() - grow + reach * 0.35, r.right() + grow, r.bottom() + grow + reach * 0.35)?;
            pixmap.fill_path(&rounded(layer, corner + grow)?, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
    Some(pixmap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::{Click, Keys, Move, to_hex};

    const SIZE: (u32, u32) = (640, 360);
    const BIG: (u32, u32) = (4000, 4000);

    /// Every pixel different from its neighbours.
    fn picture() -> RgbaImage {
        RgbaImage::from_fn(SIZE.0, SIZE.1, |x, y| image::Rgba([(x * 7) as u8, (y * 5) as u8, (x + y) as u8, 255]))
    }

    fn track() -> Arc<Track> {
        let red = RgbaImage::from_pixel(32, 32, image::Rgba([255, 0, 0, 255]));
        let shape = crate::track::Shape { png: to_hex(&drawer_win::png::encode_png(&red, 1.0)), hotspot: (0.0, 0.0), width: 16.0 };
        Arc::new(Track {
            version: 1,
            width: SIZE.0,
            height: SIZE.1,
            scale: 1.0,
            shapes: vec![shape],
            moves: vec![Move(0.0, 320.0, 180.0, 0), Move(5000.0, 320.0, 180.0, 0)],
            clicks: vec![Click(3000.0, 100.0, 100.0, 3100.0)],
            keys: vec![Keys(1000.0, "Ctrl+C".into())],
        })
    }

    #[test]
    fn a_plain_look_changes_no_pixel() {
        let scene = Scene::new(Look::default(), None, SIZE, 5000.0, BIG);
        assert_eq!(scene.draw(&picture(), 1000.0), picture());
        assert!(Look::default().is_plain(false) && !Look::default().is_plain(true));
    }

    #[test]
    fn the_background_shows_around_the_recording() {
        let look = Look { background: Some(7), shape: Shape::Square, ..Default::default() };
        let scene = Scene::new(look, None, SIZE, 5000.0, BIG);
        let dark = RgbaImage::from_pixel(SIZE.0, SIZE.1, image::Rgba([10, 10, 10, 255]));
        let out = scene.draw(&dark, 0.0);
        assert_eq!(out.dimensions(), (1080, 1080));
        assert_eq!(out.get_pixel(5, 5).0, [255, 255, 255, 255]);
        assert_eq!(out.get_pixel(540, 540).0, [10, 10, 10, 255]);
        let corner = (scene.place.left() as u32, scene.place.top() as u32);
        assert!(out.get_pixel(corner.0, corner.1)[0] > 100, "its corners are round");
        assert!(out.pixels().all(|p| p[3] == 255));
    }

    #[test]
    fn a_zoom_makes_the_middle_bigger() {
        let look = Look { zooms: vec![Zoom { from: 0.0, to: 5000.0, scale: 2.0 }], ..Default::default() };
        // A white square a quarter of the width, in the middle.
        let p = RgbaImage::from_fn(SIZE.0, SIZE.1, |x, y| image::Rgba(if (240..400).contains(&x) && (100..260).contains(&y) { [255; 4] } else { [0, 0, 0, 255] }));
        let white = |t| Scene::new(look.clone(), None, SIZE, 5000.0, BIG).draw(&p, t).pixels().filter(|p| p[0] > 127).count();
        assert_eq!(white(0.0), 160 * 160);
        assert!((white(2500.0) as i32 - 320 * 320).abs() < 400, "{}", white(2500.0));
    }

    #[test]
    fn the_pointer_click_and_keys_are_drawn() {
        let look = Look { pointer: 2.0, keys: true, ..Default::default() };
        let black = RgbaImage::from_pixel(SIZE.0, SIZE.1, image::Rgba([0, 0, 0, 255]));
        let at = |t| Scene::new(look.clone(), Some(track()), SIZE, 5000.0, BIG).draw(&black, t);
        let still = at(100.0);
        assert_eq!(still.get_pixel(330, 190).0, [255, 0, 0, 255], "the pointer");
        assert_eq!(still.pixels().filter(|p| p[0] == 255).count(), 32 * 32, "twice its 16 pixels");
        let lit = |image: &RgbaImage, x: std::ops::Range<u32>, y: std::ops::Range<u32>| x.flat_map(|x| y.clone().map(move |y| (x, y))).filter(|(x, y)| image.get_pixel(*x, *y)[0] > 20).count();
        assert_eq!(lit(&still, 60..140, 60..140), 0);
        assert!(lit(&at(3100.0), 60..140, 60..140) > 200, "the click");
        assert_eq!(lit(&still, 200..440, 300..360), 0);
        assert!(lit(&at(1200.0), 200..440, 300..360) > 500, "the keys");
        assert_eq!(lit(&at(2700.0), 200..440, 300..360), 0, "gone again");
    }

    #[test]
    fn a_small_preview_looks_like_the_big_one() {
        let look = Look { background: Some(1), ..Default::default() };
        let p = RgbaImage::from_fn(1280, 720, |x, y| image::Rgba([(x / 5) as u8, (y / 3) as u8, 90, 255]));
        let big = Scene::new(look.clone(), None, (1280, 720), 1000.0, BIG).draw(&p, 0.0);
        let small = Scene::new(look, None, (1280, 720), 1000.0, (320, 320)).draw(&p, 0.0);
        assert_eq!(small.dimensions(), (320, 180));
        for (x, y) in [(20, 20), (160, 90), (300, 170), (100, 50)] {
            let (a, b) = (small.get_pixel(x, y), big.get_pixel(x * 4 + 2, y * 4 + 2));
            assert!((0..3).all(|i| a[i].abs_diff(b[i]) < 8), "{x},{y}: {a:?} {b:?}");
        }
    }
}
