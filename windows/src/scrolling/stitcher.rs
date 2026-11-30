//! Joins frames of a scrolling page into one tall image. Each frame is reduced to row
//! fingerprints (64 averaged gray values per row); the shift that best lines up the new
//! frame with the last kept one says how many new rows to append.
//! Straight port of the Mac `ScrollStitcher`.

use image::RgbaImage;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// The first frame, kept whole.
    Started,
    /// Nothing moved (or only a blinking cursor).
    Unchanged,
    /// This many new rows were appended.
    Added(u32),
    /// No convincing match: scrolled too far between frames, or scrolled up.
    LostTrack,
    /// The height limit was reached.
    Full,
}

pub struct Stitcher {
    strips: Vec<RgbaImage>,
    previous_rows: Vec<u8>,
    frame_w: u32,
    frame_h: u32,
    height: u32,
}

impl Default for Stitcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Stitcher {
    pub const MAX_HEIGHT: u32 = 30_000;

    pub fn new() -> Self {
        Stitcher { strips: Vec::new(), previous_rows: Vec::new(), frame_w: 0, frame_h: 0, height: 0 }
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn add(&mut self, frame: &RgbaImage) -> Outcome {
        let rows = row_fingerprints(frame);
        if self.strips.is_empty() {
            self.strips.push(frame.clone());
            self.previous_rows = rows;
            self.frame_w = frame.width();
            self.frame_h = frame.height();
            self.height = frame.height();
            return Outcome::Started;
        }
        if frame.width() != self.frame_w || frame.height() != self.frame_h {
            return Outcome::Unchanged;
        }
        let Some(shift) = best_shift(&self.previous_rows, &rows, self.frame_h as usize) else {
            return Outcome::LostTrack;
        };
        let shift = shift as u32;
        if shift == 0 {
            return Outcome::Unchanged;
        }
        if self.height + shift > Self::MAX_HEIGHT {
            return Outcome::Full;
        }
        // Copy just the new rows, so the strip doesn't keep the whole frame in memory.
        let strip = image::imageops::crop_imm(frame, 0, self.frame_h - shift, self.frame_w, shift).to_image();
        self.strips.push(strip);
        self.previous_rows = rows;
        self.height += shift;
        Outcome::Added(shift)
    }

    /// The strips stacked top to bottom.
    pub fn compose(&self) -> Option<RgbaImage> {
        if self.strips.is_empty() {
            return None;
        }
        let row_bytes = self.frame_w as usize * 4;
        let mut data = Vec::with_capacity(row_bytes * self.height as usize);
        for strip in &self.strips {
            data.extend_from_slice(strip.as_raw());
        }
        RgbaImage::from_raw(self.frame_w, self.height, data)
    }
}

const COLUMNS: usize = 64;

/// 64 columns per row: the average luma of each column band.
pub fn row_fingerprints(frame: &RgbaImage) -> Vec<u8> {
    let (w, h) = (frame.width() as usize, frame.height() as usize);
    let raw = frame.as_raw();
    // Column band of each pixel, and how many pixels each band holds.
    let band: Vec<usize> = (0..w).map(|x| (x * COLUMNS / w.max(1)).min(COLUMNS - 1)).collect();
    let mut counts = [0u32; COLUMNS];
    for &b in &band {
        counts[b] += 1;
    }
    let mut out = vec![0u8; COLUMNS * h];
    let mut sums = [0u32; COLUMNS];
    for y in 0..h {
        sums.fill(0);
        let row = &raw[y * w * 4..(y + 1) * w * 4];
        for (x, p) in row.chunks_exact(4).enumerate() {
            sums[band[x]] += (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000;
        }
        for c in 0..COLUMNS {
            out[y * COLUMNS + c] = (sums[c] + counts[c].max(1) / 2).checked_div(counts[c].max(1)).unwrap_or(0) as u8;
        }
    }
    out
}

/// The scroll distance (in rows) that best lines `next` up with `previous`, or `None` when
/// no shift matches convincingly.
///
/// After scrolling down by `s` rows, row `i` of the new frame should look like row `i + s`
/// of the previous one. Each candidate is scored by the mean absolute difference over up
/// to about 240 sampled overlapping rows; the smallest score wins if it is at most 4.
pub fn best_shift(previous: &[u8], next: &[u8], height: usize) -> Option<usize> {
    let h = height;
    let min_overlap = (h / 5).max(12);
    if h <= min_overlap || previous.len() != next.len() {
        return None;
    }
    let mut best = (usize::MAX, f64::MAX);
    for shift in 0..=(h - min_overlap) {
        let overlap = h - shift;
        let row_step = (overlap / 240).max(1);
        let (mut total, mut count) = (0u64, 0u64);
        let mut i = 0;
        while i < overlap {
            let a = &previous[(i + shift) * COLUMNS..(i + shift + 1) * COLUMNS];
            let b = &next[i * COLUMNS..(i + 1) * COLUMNS];
            total += a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as u64).sum::<u64>();
            count += COLUMNS as u64;
            i += row_step;
        }
        let score = total as f64 / count as f64;
        if score < best.1 {
            best = (shift, score);
        }
    }
    (best.1 <= 4.0).then_some(best.0)
}

/// A deterministic test page for checking stitching and tall images: every row has 32-px
/// blocks whose color comes from a hash of the row and block, so no two rows look alike.
pub fn sample_page(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        let mut s = (y as u64)
            .wrapping_mul(6364136223846793005)
            .wrapping_add(((x / 32) as u64).wrapping_mul(1442695040888963407).wrapping_add(1));
        s ^= s >> 33;
        s = s.wrapping_mul(0xff51afd7ed558ccd);
        s ^= s >> 29;
        let v = (s & 0xFF) as u8;
        image::Rgba([v, v.wrapping_mul(3), v ^ 0x5A, 255])
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn tall(w: u32, h: u32) -> RgbaImage {
        sample_page(w, h)
    }

    fn crop(src: &RgbaImage, top: u32, height: u32) -> RgbaImage {
        image::imageops::crop_imm(src, 0, top, src.width(), height).to_image()
    }

    #[test]
    fn stitches_mac_sample_steps_exactly() {
        let src = tall(800, 3000);
        let mut s = Stitcher::new();
        let mut top = 0;
        for step in [0, 40, 120, 90, 250, 15, 300, 0, 180] {
            top += step;
            let o = s.add(&crop(&src, top, 700));
            if top == 0 {
                assert_eq!(o, Outcome::Started);
            } else if step == 0 {
                assert_eq!(o, Outcome::Unchanged);
            } else {
                assert_eq!(o, Outcome::Added(step));
            }
        }
        let out = s.compose().unwrap();
        assert!(out == crop(&src, 0, top + 700), "stitched image differs from the original");
    }

    #[test]
    fn big_jump_loses_track() {
        let src = tall(800, 3000);
        let mut s = Stitcher::new();
        s.add(&crop(&src, 0, 700));
        assert_eq!(s.add(&crop(&src, 600, 700)), Outcome::LostTrack);
    }

    #[test]
    fn stops_at_max_height() {
        let src = tall(64, 31_000);
        let mut s = Stitcher::new();
        let mut top = 0;
        let mut last = s.add(&crop(&src, 0, 1000));
        while last != Outcome::Full && top + 750 + 1000 <= 31_000 {
            top += 750;
            last = s.add(&crop(&src, top, 1000));
        }
        assert_eq!(last, Outcome::Full);
        assert!(s.height() <= Stitcher::MAX_HEIGHT);
    }

    #[test]
    fn different_size_frame_is_ignored() {
        let mut s = Stitcher::new();
        s.add(&tall(800, 700));
        assert_eq!(s.add(&tall(801, 700)), Outcome::Unchanged);
    }

    #[test]
    fn fingerprint_has_64_values_per_row() {
        assert_eq!(row_fingerprints(&tall(800, 10)).len(), 640);
    }
}
