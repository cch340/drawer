//! Reads a recording back, to check it: what's in it, and (for the harness's test pattern)
//! whether sound and picture are in step, the colors right and the frames all there.

use crate::clock::SECOND;
use crate::encoder::{attributes, start_media_foundation};
use crate::mixer::RATE;
use crate::pattern;
use std::path::Path;
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{HSTRING, Result};

#[derive(Debug, Default)]
pub struct Contents {
    pub size: (u32, u32),
    pub seconds: f64,
    pub bytes: u64,
    pub frames: usize,
    /// The longest time between two frames, in milliseconds.
    pub longest_gap: f64,
    /// Its colors are marked as BT.709.
    pub marked_709: bool,
    pub sound_seconds: Option<f64>,
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const SOUND: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

fn open(path: &Path, stream: u32) -> Result<IMFSourceReader> {
    start_media_foundation()?;
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &attributes(1)?)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(stream, true)?;
        Ok(reader)
    }
}

/// Every sample of the stream, with its time.
fn each(reader: &IMFSourceReader, stream: u32, mut f: impl FnMut(i64, &IMFSample) -> Result<()>) -> Result<()> {
    loop {
        let (mut flags, mut at, mut sample) = (0, 0, None);
        unsafe { reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))? };
        if let Some(sample) = sample {
            f(at, &sample)?;
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Ok(());
        }
    }
}

/// What's in the file, without decoding it.
pub fn contents(path: &Path) -> Result<Contents> {
    let mut c = Contents { bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0), ..Default::default() };
    unsafe {
        let reader = open(path, VIDEO)?;
        let kind = reader.GetNativeMediaType(VIDEO, 0)?;
        let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
        c.size = ((size >> 32) as u32, size as u32);
        c.marked_709 = kind.GetUINT32(&MF_MT_YUV_MATRIX) == Ok(MFVideoTransferMatrix_BT709.0 as u32);
        let mut times = Vec::new();
        let mut end = 0;
        each(&reader, VIDEO, |at, sample| {
            times.push(at);
            end = end.max(at + sample.GetSampleDuration()?);
            Ok(())
        })?;
        times.sort();
        c.frames = times.len();
        c.seconds = end as f64 / SECOND as f64;
        c.longest_gap = times.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0) as f64 / 10_000.0;
        if let Ok(reader) = open(path, SOUND) {
            let mut end = 0;
            each(&reader, SOUND, |at, sample| {
                end = end.max(at + sample.GetSampleDuration()?);
                Ok(())
            })?;
            c.sound_seconds = Some(end as f64 / SECOND as f64);
        }
    }
    Ok(c)
}

/// How a recording of the test pattern came out.
#[derive(Debug, Default)]
pub struct Findings {
    /// For each flash, how much later its tone comes, in milliseconds.
    pub sound_after_picture: Vec<f64>,
    /// When each flash and tone starts, in seconds.
    pub flashes: Vec<f64>,
    pub tones: Vec<f64>,
    pub decoded: usize,
    /// The furthest any patch's color is from what was drawn, out of 255.
    pub color_error: f64,
    /// When that was, in seconds, and how many frames were clearly off.
    pub worst_at: f64,
    pub off_frames: usize,
    pub colors: Vec<[f64; 3]>,
    /// Different pictures of the pattern seen, and how many it drew from the first to the last.
    pub seen: usize,
    pub drawn: usize,
    /// The most it drew between two frames.
    pub jump: usize,
}

struct Nv12<'a> {
    data: &'a [u8],
    pitch: usize,
    height: usize,
}

impl Nv12<'_> {
    fn luma(&self, (x, y): (u32, u32)) -> f64 {
        self.data[y as usize * self.pitch + x as usize] as f64
    }

    /// The color at a point, by BT.709.
    fn rgb(&self, (x, y): (u32, u32)) -> [f64; 3] {
        let at = self.pitch * self.height + y as usize / 2 * self.pitch + (x as usize & !1);
        let y = (self.luma((x, y)) - 16.0) * 255.0 / 219.0;
        let (cb, cr) = ((self.data[at] as f64 - 128.0) * 255.0 / 224.0, (self.data[at + 1] as f64 - 128.0) * 255.0 / 224.0);
        [y + 1.5748 * cr, y - 0.1873 * cb - 0.4681 * cr, y + 1.8556 * cb]
    }
}

pub fn pattern(path: &Path) -> Result<Findings> {
    let mut found = Findings::default();
    let (mut flashes, mut was_on, mut last) = (Vec::new(), true, None::<u32>);
    unsafe {
        let reader = open(path, VIDEO)?;
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        reader.SetCurrentMediaType(VIDEO, None, &kind)?;
        let mut height = reader.GetCurrentMediaType(VIDEO)?.GetUINT64(&MF_MT_FRAME_SIZE)? as u32 as usize;
        each(&reader, VIDEO, |at, sample| {
            // The decoder may round the height up once it has seen the video.
            height = reader.GetCurrentMediaType(VIDEO)?.GetUINT64(&MF_MT_FRAME_SIZE)? as u32 as usize;
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut data, mut max, mut len) = (std::ptr::null_mut(), 0, 0);
            buffer.Lock(&mut data, Some(&mut max), Some(&mut len))?;
            found.decoded += 1;
            let data = std::slice::from_raw_parts(data, len as usize);
            let frame = Nv12 { data, pitch: len as usize * 2 / 3 / height, height };
            let on = frame.luma(pattern::FLASHING) > 128.0;
            if on && !was_on {
                flashes.push(at);
            }
            was_on = on;
            let number = (0..10).map(|bit| ((frame.luma((bit * 32 + 16, pattern::STRIP_Y)) > 128.0) as u32) << bit).sum::<u32>();
            if let Some(last) = last
                && number != last
            {
                found.seen += 1;
                let on = ((number + 1024 - last) % 1024) as usize;
                found.drawn += on;
                found.jump = found.jump.max(on);
            }
            last = Some(number);
            found.colors = (0..4).map(|i| frame.rgb(pattern::patch(i))).collect();
            let off = found.colors.iter().zip(pattern::PATCHES).flat_map(|(color, wanted)| (0..3).map(move |i| (color[i] - wanted[i] as f64).abs())).fold(0.0, f64::max);
            found.off_frames += (off >= 8.0) as usize;
            if off > found.color_error {
                (found.color_error, found.worst_at) = (off, at as f64 / SECOND as f64);
            }
            buffer.Unlock()
        })?;
    }
    found.tones = tones(path).unwrap_or_default();
    found.flashes = flashes.iter().map(|at| *at as f64 / SECOND as f64).collect();
    for flash in found.flashes.iter().copied() {
        if let Some(tone) = found.tones.iter().copied().min_by(|a, b| (a - flash).abs().total_cmp(&(b - flash).abs()))
            && (tone - flash).abs() < 0.4
        {
            found.sound_after_picture.push((tone - flash) * 1000.0);
        }
    }
    Ok(found)
}

/// When each of the pattern's tones starts, in seconds.
fn tones(path: &Path) -> Result<Vec<f64>> {
    let mut sound: Vec<f32> = Vec::new();
    unsafe {
        let reader = open(path, SOUND)?;
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        reader.SetCurrentMediaType(SOUND, None, &kind)?;
        each(&reader, SOUND, |at, sample| {
            let start = (at as i128 * RATE as i128 / SECOND as i128).max(0) as usize;
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut data, mut len) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut len))?;
            let samples = std::slice::from_raw_parts(data as *const f32, len as usize / 4);
            sound.resize(sound.len().max(start + samples.len() / 2), 0.0);
            for (i, frame) in samples.as_chunks::<2>().0.iter().enumerate() {
                sound[start + i] = frame[0];
            }
            buffer.Unlock()
        })?;
    }
    Ok(onsets(&sound))
}

/// Where the tone comes in, to about a millisecond, whatever else is playing.
fn onsets(sound: &[f32]) -> Vec<f64> {
    const HOP: usize = 24;
    const WINDOW: usize = 96;
    let level: Vec<f32> = (0..sound.len().saturating_sub(WINDOW) / HOP)
        .map(|h| {
            let (mut re, mut im) = (0.0f32, 0.0f32);
            for i in 0..WINDOW {
                let n = h * HOP + i;
                let turn = ((n as f64 * pattern::TONE as f64 / RATE as f64).fract() * std::f64::consts::TAU) as f32;
                re += sound[n] * turn.cos();
                im += sound[n] * turn.sin();
            }
            (re * re + im * im).sqrt()
        })
        .collect();
    let top = {
        let mut sorted = level.clone();
        sorted.sort_by(f32::total_cmp);
        // The tone is on a tenth of the time.
        sorted.get(sorted.len() * 95 / 100).copied().unwrap_or(0.0)
    };
    if top < 0.02 {
        return Vec::new();
    }
    let mut starts: Vec<f64> = Vec::new();
    for h in 1..level.len() {
        // The middle of the first window that's half tone.
        let at = (h * HOP + WINDOW / 2) as f64 / RATE as f64;
        if level[h - 1] < top / 2.0 && level[h] >= top / 2.0 && starts.last().is_none_or(|s| at - s > 0.5) {
            starts.push(at);
        }
    }
    starts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_are_found_under_other_sound() {
        let sound: Vec<f32> = (0..RATE as usize * 4)
            .map(|n| {
                let t = n as f32 / RATE as f32;
                let on = n >= RATE as usize && n % (RATE as usize) < 4800;
                let turn = |hz: f32| (t as f64 * hz as f64).fract() as f32 * std::f32::consts::TAU;
                turn(220.0).sin() * 0.05 + if on { turn(pattern::TONE).sin() * 0.02 } else { 0.0 }
            })
            .collect();
        let found = onsets(&sound);
        assert_eq!(found.len(), 3, "{found:?}");
        for (i, at) in found.iter().enumerate() {
            assert!((at - (i + 1) as f64).abs() < 0.0015, "{found:?}");
        }
        assert!(onsets(&vec![0.0; 96_000]).is_empty());
    }
}
