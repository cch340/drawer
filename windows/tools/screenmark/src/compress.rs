//! Makes a smaller copy of any video on this PC: how small each choice makes it (`plan`), and
//! making it (`video`). The original never changes.

use crate::encoder::{VideoFormat, bitrate};
use crate::export::{self, Progress, text};
use crate::mp4;
use crate::reader::{Frames, Sounds, fit_inside};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use crate::clock::SECOND;

/// The video to make smaller.
#[derive(Clone, Debug)]
pub struct Source {
    pub path: PathBuf,
    pub size: (u32, u32),
    pub fps: u32,
    /// In 100 ns.
    pub length: i64,
    pub bytes: u64,
    pub sound: bool,
    /// Shown and heard this much later than Windows says, in 100 ns.
    late: (i64, i64),
    /// Its first frame, small.
    pub picture: Option<RgbaImage>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Goal {
    Best,
    Balanced,
    Small,
    /// At most this many bytes.
    Limit(u64),
}

/// The limits offered, in MB: what chats and email take.
pub const LIMITS: [u64; 5] = [10, 16, 25, 50, 100];
pub const MB: u64 = 1_000_000;

/// How a video is made smaller.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Plan {
    /// What it has to fit in, and the size that makes it.
    max: (u32, u32),
    pub size: (u32, u32),
    pub fps: u32,
    /// Bits a second.
    pub video: u32,
    /// Bytes a second.
    pub sound: Option<u32>,
    limit: Option<u64>,
}

/// Bytes a second that say where each frame and packet of sound is.
const INDEX: f64 = 1000.0;
/// Fewer bits to a pixel than this isn't worth looking at.
const LEAST: f64 = 0.02;
/// The most that every graphics card encodes.
const LONGEST: u32 = 4096;

impl Source {
    pub fn open(path: &Path) -> Result<Source, String> {
        let read = |max| Frames::open(path, max).map_err(why);
        let mut whole = read((u32::MAX, u32::MAX))?;
        let mut late = (0, 0);
        if let Ok(starts) = mp4::starts(path) {
            whole.length = starts.length.unwrap_or(whole.length);
            late.0 = starts.picture - whole.first().map_err(why)?;
            if let Some(mut s) = Sounds::open(path) {
                late.1 = starts.sound - s.first().map_err(why)?;
            }
        }
        if whole.length <= 0 {
            return Err("It doesn't say how long it is".into());
        }
        let picture = read((640, 640))?.at(0).map_err(why)?;
        Ok(Source {
            path: path.into(),
            size: whole.size,
            fps: whole.fps,
            length: whole.length,
            bytes: std::fs::metadata(path).map_err(|e| e.to_string())?.len(),
            sound: Sounds::any(path),
            late,
            picture,
        })
    }

    pub fn seconds(&self) -> f64 {
        self.length as f64 / SECOND as f64
    }

    /// The box its shorter side fits in when that's at most `side`.
    fn within(&self, side: u32) -> (u32, u32) {
        let (w, h) = (self.size.0 as f64, self.size.1 as f64);
        let scale = (side as f64 / w.min(h)).min(LONGEST as f64 / w.max(h)).min(1.0);
        ((w * scale).round() as u32, (h * scale).round() as u32)
    }

    fn plan(&self, side: u32, fps: u32, sound: u32) -> Plan {
        let max = self.within(side);
        Plan { max, size: fit_inside(self.size, max), fps: self.fps.min(fps), video: 0, sound: self.sound.then_some(sound), limit: None }
    }
}

fn why(e: windows::core::Error) -> String {
    use windows::Win32::Media::MediaFoundation::{MF_E_INVALIDMEDIATYPE, MF_E_TOPO_CODEC_NOT_FOUND};
    if [MF_E_TOPO_CODEC_NOT_FOUND, MF_E_INVALIDMEDIATYPE].contains(&e.code()) {
        return "Windows can't read this kind of video. For one from an iPhone, get “HEVC Video Extensions” from the Microsoft Store".into();
    }
    format!("It can't be read as a video ({e})")
}

impl Plan {
    /// About how big it will be.
    pub fn bytes(&self, seconds: f64) -> u64 {
        ((self.video as f64 / 8.0 + self.sound.unwrap_or(0) as f64 + INDEX) * seconds) as u64
    }
}

/// How to reach `goal`, or why it can't be.
pub fn plan(from: &Source, goal: Goal) -> Result<Plan, String> {
    let seconds = from.seconds();
    // What the video has now, as far as the file's size says.
    let now = from.bytes as f64 * 8.0 / seconds;
    let quality = |side, fps, sound, per_pixel, of_now| {
        let mut p = from.plan(side, fps, sound);
        let wanted = bitrate(p.size, p.fps, per_pixel).min(now * of_now - p.sound.unwrap_or(0) as f64 * 8.0);
        p.video = wanted.max(bitrate(p.size, p.fps, LEAST)) as u32;
        p
    };
    let plan = match goal {
        Goal::Best => quality(2160, 60, 20_000, 0.1, 0.9),
        Goal::Balanced => quality(1080, 60, 16_000, 0.06, 0.6),
        Goal::Small => quality(720, 30, 12_000, 0.05, 0.35),
        Goal::Limit(limit) => {
            if from.bytes <= limit {
                return Err(format!("It's already under {} MB", limit / MB));
            }
            let best = quality(2160, 60, 20_000, 0.1, 0.9);
            // The encoder only comes close to what it's asked for.
            let room = limit as f64 * 0.94;
            if best.bytes(seconds) as f64 <= room {
                Plan { limit: Some(limit), ..best }
            } else {
                let mut fits = None;
                for side in [2160, 1440, 1080, 720, 540, 360, 240] {
                    let mut p = from.plan(side, 30, 12_000);
                    let left = (room / seconds - INDEX - p.sound.unwrap_or(0) as f64) * 8.0;
                    let enough = |per_pixel| left >= bitrate(p.size, p.fps, per_pixel);
                    p.video = left.min(best.video as f64) as u32;
                    p.limit = Some(limit);
                    // Better small and clear than big and blurred.
                    if enough(0.045) || (side == 240 && enough(LEAST)) {
                        fits = Some(p);
                        break;
                    }
                }
                fits.ok_or_else(|| format!("It's too long to fit in {} MB. Try a bigger limit", limit / MB))?
            }
        }
    };
    if plan.bytes(seconds) as f64 > from.bytes as f64 * 0.97 {
        return Err("It's about as small as this makes it already".into());
    }
    Ok(plan)
}

/// Writes the smaller video to `to`, which mustn't exist yet. Nothing is left there if it fails,
/// or if it comes out no smaller.
pub fn video(from: &Source, plan: Plan, to: &Path, progress: &Progress) -> Result<(), String> {
    let part = to.with_extension("export.mp4");
    let mut plan = plan;
    let mut result = Err("It couldn't be made small enough. Try a bigger limit".into());
    for _ in 0..3 {
        let made = encode(from, &plan, &part, progress).and_then(|()| mp4::copy(&part, to, i64::MAX).map_err(|e| e.to_string()));
        let bytes = std::fs::metadata(to).map_or(u64::MAX, |m| m.len());
        match (made, plan.limit) {
            (Err(e), _) => result = Err(e),
            // Its detail took more than was asked for: again, with less.
            (Ok(_), Some(limit)) if bytes > limit => {
                plan.video = (plan.video as f64 * limit as f64 / bytes as f64 * 0.93) as u32;
                continue;
            }
            (Ok(_), _) if bytes >= from.bytes => result = Err("It came out no smaller, so it wasn't kept".into()),
            (Ok(_), _) => result = Ok(()),
        }
        break;
    }
    let _ = std::fs::remove_file(&part);
    if result.is_err() {
        let _ = std::fs::remove_file(to);
    }
    result
}

fn encode(from: &Source, plan: &Plan, part: &Path, progress: &Progress) -> Result<(), String> {
    let sounds = match plan.sound {
        // Never a silent copy without a word.
        Some(rate) => {
            let mut sounds = Sounds::open(&from.path).ok_or("Windows can't read its sound")?;
            sounds.late = from.late.1;
            Some((sounds, rate))
        }
        None => None,
    };
    let format = VideoFormat { w: plan.size.0, h: plan.size.1, fps: plan.fps, bitrate: plan.video };
    export::write(part, (0, from.length), format, sounds, progress, |count, take| {
        // The graphics card scales as it reads, so nothing is drawn here.
        let (read, pictures) = mpsc::sync_channel::<Result<(i64, RgbaImage), String>>(3);
        std::thread::scope(|s| {
            s.spawn(move || {
                export::give_way();
                if let Err(e) = frames(from, plan, count, &read) {
                    let _ = read.send(Err(e));
                }
            });
            // Moved in, so that the reader stops when this does.
            for frame in pictures {
                let (n, picture) = frame?;
                take(n, picture)?;
            }
            Ok(())
        })
    })
}

/// Sends the frame shown at each of the new video's ticks: the last one again while nothing changes.
fn frames(from: &Source, plan: &Plan, count: i64, to: &mpsc::SyncSender<Result<(i64, RgbaImage), String>>) -> Result<(), String> {
    let mut frames = Frames::open(&from.path, plan.max).map_err(text)?;
    let mut shown = None;
    for n in 0..count {
        if let Some(p) = frames.forward(n * SECOND / plan.fps as i64 - from.late.0).map_err(text)? {
            shown = Some(p);
        }
        // The sound may start before the picture: the first one is shown meanwhile.
        if shown.is_none() {
            shown = frames.at(0).map_err(text)?;
        }
        let Some(p) = &shown else { return Err("It has no pictures".into()) };
        if to.send(Ok((n, p.clone()))).is_err() {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(size: (u32, u32), fps: u32, seconds: f64, bytes: u64) -> Source {
        Source { path: "a.mp4".into(), size, fps, length: (seconds * SECOND as f64) as i64, bytes, sound: true, late: (0, 0), picture: None }
    }

    #[test]
    fn each_choice_is_smaller_than_the_one_before() {
        // A phone's minute, a 4K one, a sideways one, and an ordinary 720p one.
        for (size, fps, bytes) in [((1920, 1080), 30, 125 * MB), ((3840, 2160), 60, 400 * MB), ((1080, 1920), 30, 125 * MB), ((1280, 720), 30, 30 * MB)] {
            let s = source(size, fps, 60.0, bytes);
            let sizes = [Goal::Best, Goal::Balanced, Goal::Small].map(|g| plan(&s, g).unwrap().bytes(60.0));
            assert!(bytes > sizes[0] && sizes[0] > sizes[1] && sizes[1] > sizes[2], "{size:?}: {sizes:?}");
        }
        let tall = plan(&source((1080, 1920), 60, 60.0, 125 * MB), Goal::Small).unwrap();
        assert_eq!((tall.size, tall.fps), ((720, 1280), 30));
    }

    #[test]
    fn a_limit_is_kept_by_making_the_picture_smaller() {
        let long = source((1920, 1080), 30, 600.0, 1200 * MB);
        let mut last = u32::MAX;
        for limit in [100, 50, 25] {
            let p = plan(&long, Goal::Limit(limit * MB)).unwrap();
            assert!(p.bytes(600.0) < limit * MB && p.size.1 <= last, "{limit}: {p:?}");
            last = p.size.1;
        }
        assert!(last < 720);
        assert!(plan(&source((1920, 1080), 30, 7200.0, 9000 * MB), Goal::Limit(10 * MB)).unwrap_err().contains("too long"));
        assert!(plan(&source((1920, 1080), 30, 10.0, 9 * MB), Goal::Limit(10 * MB)).unwrap_err().contains("already under"));
        let short = plan(&source((1920, 1080), 30, 10.0, 60 * MB), Goal::Limit(50 * MB)).unwrap();
        assert_eq!(short.size, (1920, 1080), "room for all of it");
    }

    #[test]
    fn one_that_is_small_already_is_left_alone() {
        let s = source((1920, 1080), 30, 60.0, 5 * MB);
        assert!(plan(&s, Goal::Best).is_err() && plan(&s, Goal::Balanced).is_err());
    }

    #[test]
    fn wide_ones_fit_the_encoder() {
        let p = plan(&source((5120, 1440), 60, 60.0, 400 * MB), Goal::Best).unwrap();
        assert_eq!(p.size, (4096, 1152));
    }
}
