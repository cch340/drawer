//! Writes the edited recording: a video, or a GIF.

use crate::clock::SECOND;
use crate::compose::{Look, Scene};
use crate::encoder::{Encoder, SOUND, VideoFormat};
use crate::motion::Motion;
use crate::mp4;
use crate::mixer::{Frame, RATE};
use crate::reader::{Frames, Sounds};
use crate::screen::{Converter, Gpu, monitor_at};
use crate::track::Track;
use image::RgbaImage;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// What to export.
#[derive(Clone)]
pub struct Job {
    pub from: PathBuf,
    /// The part that's kept, in 100 ns.
    pub start: i64,
    pub end: i64,
    pub look: Look,
    pub track: Option<Arc<Track>>,
}

/// How far an export is, and a way to end it.
#[derive(Default)]
pub struct Progress {
    thousandths: AtomicU32,
    pub cancelled: AtomicBool,
}

pub const CANCELLED: &str = "cancelled";

impl Progress {
    pub fn part(&self) -> f32 {
        self.thousandths.load(Ordering::Relaxed) as f32 / 1000.0
    }

    pub(crate) fn at(&self, done: i64, all: i64) -> Result<(), String> {
        self.thousandths.store((done * 1000 / all.max(1)) as u32, Ordering::Relaxed);
        if self.cancelled.load(Ordering::Relaxed) { Err(CANCELLED.into()) } else { Ok(()) }
    }
}

/// Lets this thread give way to everything else: a recording may be going on.
pub(crate) fn give_way() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

fn milliseconds(at: i64) -> f32 {
    (at as f64 * 1000.0 / SECOND as f64) as f32
}

const LARGEST: (u32, u32) = (7680, 4320);

pub(crate) fn text(e: windows::core::Error) -> String {
    e.to_string()
}

impl Job {
    fn seconds(&self) -> f64 {
        (self.end - self.start) as f64 / SECOND as f64
    }

    /// When frame `n` of `per` a second is, in the recording.
    fn at(&self, n: i64, per: f64) -> i64 {
        self.start + (n as f64 * SECOND as f64 / per).round() as i64
    }

    /// Draws the frames with these `numbers`, `per` of them a second, of the part that's kept, and
    /// gives each to `take`, in order. Reading, drawing and taking each have a thread.
    fn draw(&self, per: f64, max: (u32, u32), numbers: impl Iterator<Item = i64> + Send, mut take: impl FnMut(i64, RgbaImage) -> Result<(), String>) -> Result<(), String> {
        let whole = Frames::open(&self.from, LARGEST).map_err(text)?;
        let scene = Scene::new(self.look.clone(), self.track.clone(), whole.size, milliseconds(whole.length), max);
        // Small pictures are read small: twice the size leaves something to zoom into.
        let read_max = if scene.size.0 * 2 < whole.size.0 { (scene.size.0 * 2, scene.size.1 * 2) } else { LARGEST };
        drop(whole);
        let (read, pictures) = mpsc::sync_channel::<Result<(i64, Arc<RgbaImage>), String>>(3);
        let (made, drawn) = mpsc::sync_channel::<Result<(i64, RgbaImage), String>>(3);
        std::thread::scope(|s| {
            s.spawn(move || {
                give_way();
                if let Err(e) = self.read(per, read_max, numbers, &read) {
                    let _ = read.send(Err(e));
                }
            });
            s.spawn(move || {
                give_way();
                for frame in pictures {
                    let out = frame.map(|(n, p)| (n, scene.draw(&p, milliseconds(self.at(n, per)))));
                    if made.send(out).is_err() {
                        return;
                    }
                }
            });
            for frame in drawn {
                let (n, picture) = frame?;
                take(n, picture)?;
            }
            Ok(())
        })
    }

    fn read(&self, per: f64, max: (u32, u32), numbers: impl Iterator<Item = i64>, to: &mpsc::SyncSender<Result<(i64, Arc<RgbaImage>), String>>) -> Result<(), String> {
        let mut frames = Frames::open(&self.from, max).map_err(text)?;
        frames.seek(self.start).map_err(text)?;
        let mut picture = None;
        let mut last = self.start;
        for n in numbers {
            let at = self.at(n, per);
            // Far ahead (an estimate's samples): jump there.
            if at - last > 2 * SECOND {
                frames.seek(at).map_err(text)?;
            }
            last = at;
            if let Some(p) = frames.forward(at).map_err(text)? {
                picture = Some(Arc::new(p));
            }
            let Some(p) = &picture else { continue };
            if to.send(Ok((n, p.clone()))).is_err() {
                break;
            }
        }
        Ok(())
    }
}

/// Writes the video to `to`.
pub fn video(job: &Job, to: &Path, progress: &Progress) -> Result<(), String> {
    if job.look.is_plain(job.track.is_some()) && job.start < SECOND / 120 {
        // Nothing changes but the end: the frames are copied as they are, if the file is one of ours
        // or as simple.
        if mp4::copy(&job.from, to, job.end).is_ok() {
            return Ok(());
        }
    }
    let part = to.with_extension("export.mp4");
    let result = encode(job, &part, progress).and_then(|()| mp4::copy(&part, to, i64::MAX).map(|_| ()).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&part);
    if result.is_err() {
        let _ = std::fs::remove_file(to);
    }
    result
}

fn encode(job: &Job, part: &Path, progress: &Progress) -> Result<(), String> {
    let source = Frames::open(&job.from, LARGEST).map_err(text)?;
    let (fps, size) = (source.fps, crate::reader::fit_inside(job.look.shape.size(source.size), LARGEST));
    drop(source);
    let sounds = Sounds::open(&job.from).map(|s| (s, SOUND));
    write(part, (job.start, job.end), VideoFormat::screen(size.0, size.1, fps), sounds, progress, |count, take| job.draw(fps as f64, LARGEST, 0..count, take))
}

/// Takes a frame with its number.
pub(crate) type Take<'a> = dyn FnMut(i64, RgbaImage) -> Result<(), String> + 'a;

/// Encodes a video of `(start, end)`, in 100 ns, to `part`. `sounds`: the sound with its bytes a
/// second. `frames` is told how many frames there are, and gives each, in order.
pub(crate) fn write(part: &Path, (start, end): (i64, i64), format: VideoFormat, sounds: Option<(Sounds, u32)>, progress: &Progress, frames: impl FnOnce(i64, &mut Take) -> Result<(), String>) -> Result<(), String> {
    let (size, fps, seconds) = ((format.w, format.h), format.fps, (end - start) as f64 / SECOND as f64);
    let gpu = Gpu::for_monitor(monitor_at(&Default::default()).0).map_err(text)?;
    let (mut sounds, sound) = sounds.unzip();
    if let Some(s) = &mut sounds {
        s.seek(start).map_err(text)?;
    }
    let mut encoder = Encoder::new(&gpu, part, format, sound, true).or_else(|_| Encoder::new(&gpu, part, format, sound, false)).map_err(text)?;
    let set_up = |rgba| gpu.picture(size.0, size.1, rgba).and_then(|t| Ok((Converter::new(&gpu, &t, size, size, fps)?, t)));
    let (converter, texture) = set_up(true).or_else(|_| set_up(false)).map_err(text)?;
    let count = (seconds * fps as f64).round().max(1.0) as i64;
    let all_sound = (seconds * RATE as f64).round() as u64;
    let (mut heard, mut left): (u64, Vec<Frame>) = (0, Vec::new());
    let mut hear = |until: u64, encoder: &mut Encoder| -> Result<(), String> {
        let Some(s) = &mut sounds else { return Ok(()) };
        while heard < until.min(all_sound) {
            if left.is_empty() {
                // The end: the rest is silent.
                left = s.read().map_err(text)?.unwrap_or_else(|| vec![[0.0; 2]; RATE as usize / 10]);
            }
            let n = left.len().min((all_sound - heard) as usize);
            encoder.sound(&left[..n]).map_err(text)?;
            left.drain(..n);
            heard += n as u64;
        }
        Ok(())
    };
    frames(count, &mut |n, picture| {
        progress.at(n, count)?;
        gpu.upload(&texture, &picture);
        while !encoder.frame(n, |t, slice| converter.convert(t, slice)).map_err(text)? {
            // The encoder has all it can hold.
            std::thread::sleep(Duration::from_millis(2));
        }
        hear((n + 1) as u64 * RATE as u64 / fps as u64 + RATE as u64 / 5, &mut encoder)
    })?;
    hear(all_sound, &mut encoder)?;
    encoder.finish().map_err(text)
}

/// How a GIF is made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GifSize {
    /// Its longer side at most.
    pub side: u32,
    pub fps: u32,
}

pub const GIF_SIDES: [u32; 4] = [480, 640, 800, 1080];
pub const GIF_FPS: [u32; 3] = [10, 15, 20];

/// Colors this close to what's already shown stay as they are: video is never quite still.
const SAME: u8 = 4;

struct Gif<W: Write> {
    out: gif::Encoder<W>,
    /// What's on the screen after the last frame.
    shown: RgbaImage,
    /// The frame that waits to learn how long it lasts, and when it starts, in hundredths.
    waiting: Option<(gif::Frame<'static>, i64)>,
    started: bool,
}

impl<W: Write> Gif<W> {
    fn new(to: W, size: (u32, u32)) -> Result<Gif<W>, String> {
        let mut out = gif::Encoder::new(to, size.0 as u16, size.1 as u16, &[]).map_err(|e| e.to_string())?;
        out.set_repeat(gif::Repeat::Infinite).map_err(|e| e.to_string())?;
        Ok(Gif { out, shown: RgbaImage::new(size.0, size.1), waiting: None, started: false })
    }

    /// As if `picture` were shown already.
    fn start_from(&mut self, picture: &RgbaImage) {
        self.shown = picture.clone();
        self.started = true;
    }

    /// Adds what changed since the last frame. `at`: when it starts, in hundredths of a second.
    fn add(&mut self, picture: &RgbaImage, at: i64) -> Result<(), String> {
        let first = !std::mem::replace(&mut self.started, true);
        let (mut l, mut t, mut r, mut b) = (u32::MAX, u32::MAX, 0, 0);
        let changed = |a: &[u8; 4], b: &[u8; 4]| (0..3).any(|i| a[i].abs_diff(b[i]) > SAME);
        for (x, y, p) in picture.enumerate_pixels() {
            if first || changed(&p.0, &self.shown.get_pixel(x, y).0) {
                (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
            }
        }
        if l >= r {
            // Nothing did: the last frame lasts longer.
            return Ok(());
        }
        let mut pixels = Vec::with_capacity(((r - l) * (b - t) * 4) as usize);
        for y in t..b {
            for x in l..r {
                let p = picture.get_pixel(x, y).0;
                let shown = self.shown.get_pixel_mut(x, y);
                if first || changed(&p, &shown.0) {
                    pixels.extend_from_slice(&[p[0], p[1], p[2], 255]);
                    shown.0 = p;
                } else {
                    pixels.extend_from_slice(&[0; 4]);
                }
            }
        }
        let mut frame = gif::Frame::from_rgba_speed((r - l) as u16, (b - t) as u16, &mut pixels, 10);
        (frame.left, frame.top, frame.dispose) = (l as u16, t as u16, gif::DisposalMethod::Keep);
        self.flush(at)?;
        self.waiting = Some((frame, at));
        Ok(())
    }

    fn flush(&mut self, until: i64) -> Result<(), String> {
        if let Some((mut frame, from)) = self.waiting.take() {
            // Browsers slow anything under 2 down to 10.
            frame.delay = (until - from).clamp(2, 65_535) as u16;
            self.out.write_frame(&frame).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

fn gif_max(size: GifSize) -> (u32, u32) {
    (size.side, size.side)
}

fn hundredths(n: i64, fps: u32) -> i64 {
    (n as f64 * 100.0 / fps as f64).round() as i64
}

/// Writes a GIF to `to`.
pub fn gif(job: &Job, size: GifSize, to: &Path, progress: &Progress) -> Result<(), String> {
    let count = (job.seconds() * size.fps as f64).round().max(1.0) as i64;
    let result = (|| {
        let mut file = Some(std::io::BufWriter::new(std::fs::File::create(to).map_err(|e| e.to_string())?));
        let mut gif: Option<Gif<_>> = None;
        job.draw(size.fps as f64, gif_max(size), 0..count, |n, picture| {
            progress.at(n, count)?;
            if gif.is_none() {
                gif = Some(Gif::new(file.take().expect("the first frame"), picture.dimensions())?);
            }
            gif.as_mut().expect("just made").add(&picture, hundredths(n, size.fps))
        })?;
        let mut gif = gif.ok_or("nothing was recorded there")?;
        gif.flush(hundredths(count, size.fps))?;
        gif.out.into_inner().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(to);
    }
    result
}

/// Counts bytes, and keeps none.
#[derive(Default)]
struct Counter(Arc<AtomicU32>);

impl Write for Counter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.fetch_add(bytes.len() as u32, Ordering::Relaxed);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `few` of the `numbers`, spread evenly.
fn spread(numbers: &[i64], few: usize) -> Vec<i64> {
    if numbers.len() <= few { numbers.to_vec() } else { (0..few).map(|i| numbers[(i * 2 + 1) * numbers.len() / (few * 2)]).collect() }
}

/// About how big the GIF will be: its first frame, and what changes at some places along it.
pub fn estimate(job: &Job, size: GifSize, progress: &Progress) -> Result<u64, String> {
    let count = (job.seconds() * size.fps as f64).round().max(1.0) as i64;
    let source = Frames::open(&job.from, LARGEST).map_err(text)?;
    let motion = Motion::new(job.track.as_deref(), source.size, milliseconds(source.length), &job.look.zooms, job.look.smooth);
    drop(source);
    // While a zoom moves everything changes, which takes many times more: those count on their own.
    let view = |n| motion.view(milliseconds(job.at(n, size.fps as f64)));
    let (moving, still): (Vec<i64>, Vec<i64>) = (1..count).partition(|n| view(*n) != view(n - 1));
    let (moving_few, still_few) = (spread(&moving, 10), spread(&still, 16));
    // Changes too small to draw add up over a few frames, so each comes with those before it.
    const BEFORE: i64 = 8;
    let mut numbers: Vec<i64> = moving_few.iter().chain(&still_few).flat_map(|n| (n - BEFORE).max(0)..=*n).chain([0]).collect();
    numbers.sort_unstable();
    numbers.dedup();
    let (mut first, mut moved, mut stayed) = (0u64, 0u64, 0u64);
    let mut run: Option<(Gif<Counter>, Arc<AtomicU32>, i64)> = None;
    job.draw(size.fps as f64, gif_max(size), numbers.into_iter(), |n, picture| {
        progress.at(0, 1)?;
        let (gif, bytes, last) = match run.take().filter(|r| r.2 == n - 1) {
            Some(r) => run.insert(r),
            None => {
                let counter = Counter::default();
                let bytes = counter.0.clone();
                let mut gif = Gif::new(counter, picture.dimensions())?;
                if n > 0 {
                    gif.start_from(&picture);
                }
                run.insert((gif, bytes, n))
            }
        };
        *last = n;
        let before = bytes.load(Ordering::Relaxed);
        gif.add(&picture, n * 10)?;
        gif.flush(n * 10 + 10)?;
        let wrote = (bytes.load(Ordering::Relaxed) - before) as u64;
        if n == 0 {
            first = wrote;
        } else if moving_few.contains(&n) {
            moved += wrote;
        } else if still_few.contains(&n) {
            stayed += wrote;
        }
        Ok(())
    })?;
    let all = |bytes: u64, few: usize, many: usize| (bytes as f64 / few.max(1) as f64 * many as f64) as u64;
    Ok(first + all(moved, moving_few.len(), moving.len()) + all(stayed, still_few.len(), still.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A GIF's frames as they look on the screen, with how long each lasts.
    fn played(bytes: &[u8]) -> Vec<(RgbaImage, u16)> {
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(bytes).unwrap();
        let mut screen = RgbaImage::new(decoder.width() as u32, decoder.height() as u32);
        let mut out = Vec::new();
        while let Some(f) = decoder.read_next_frame().unwrap() {
            for (i, p) in f.buffer.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[3] > 0) {
                screen.put_pixel(f.left as u32 + i as u32 % f.width as u32, f.top as u32 + i as u32 / f.width as u32, image::Rgba(*p));
            }
            out.push((screen.clone(), f.delay));
        }
        out
    }

    #[test]
    fn a_gif_keeps_only_what_changed_and_the_time_it_took() {
        let picture = |x: u32| RgbaImage::from_fn(100, 60, |px, py| image::Rgba(if (x..x + 10).contains(&px) && (20..30).contains(&py) { [250, 40, 40, 255] } else { [30, 60, 90, 255] }));
        let mut bytes = Vec::new();
        {
            let mut g = Gif::new(&mut bytes, (100, 60)).unwrap();
            for (n, x) in [10, 10, 10, 40, 60].into_iter().enumerate() {
                g.add(&picture(x), hundredths(n as i64, 15)).unwrap();
            }
            g.flush(hundredths(5, 15)).unwrap();
        }
        let frames = played(&bytes);
        assert_eq!(frames.iter().map(|f| f.1).collect::<Vec<_>>(), [20, 7, 6], "three the same are one that lasts");
        for (frame, x) in frames.iter().zip([10, 40, 60]) {
            assert!(frame.0.pixels().zip(picture(x).pixels()).all(|(a, b)| (0..3).all(|i| a[i].abs_diff(b[i]) < 12)), "at {x}");
        }
    }
}
