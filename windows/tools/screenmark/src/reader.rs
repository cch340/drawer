//! Pictures out of a video, for the finished recording's panel, trimming and GIFs.

use crate::clock::SECOND;
use crate::encoder::{attributes, start_media_foundation};
use crate::mixer::{Frame, RATE};
use crate::screen::{Gpu, monitor_at};
use image::RgbaImage;
use std::path::Path;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{GUID, HSTRING, Result};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// Reads a video's frames in order, from wherever it was last sent to.
pub struct Frames {
    reader: IMFSourceReader,
    /// The size its pictures come in.
    pub size: (u32, u32),
    /// In 100 ns.
    pub length: i64,
    /// Frames a second.
    pub fps: u32,
    /// Read already, but not due yet.
    waiting: Option<(i64, IMFSample)>,
}

impl Frames {
    /// Opens `path`, its pictures made at most `max` wide and high.
    pub fn open(path: &Path, max: (u32, u32)) -> Result<Frames> {
        start_media_foundation()?;
        // The graphics card reads a big video several times faster.
        let gpu = Gpu::for_monitor(monitor_at(&Default::default()).0).ok();
        if let Some(mut frames) = gpu.and_then(|g| Self::open_with(path, max, Some(&g)).ok())
            && frames.go(0).is_ok_and(|()| frames.waiting.as_ref().is_some_and(|(_, s)| picture(s, frames.size).is_ok()))
        {
            return Ok(frames);
        }
        Self::open_with(path, max, None)
    }

    fn open_with(path: &Path, max: (u32, u32), gpu: Option<&Gpu>) -> Result<Frames> {
        unsafe {
            let options = attributes(4)?;
            if let Some(gpu) = gpu {
                let (mut token, mut manager) = (0, None);
                MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
                let manager: IMFDXGIDeviceManager = manager.expect("no error");
                manager.ResetDevice(&gpu.device, token)?;
                options.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager)?;
                options.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            }
            // Turns frames into RGB and scales them.
            options.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &options)?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(VIDEO, true)?;
            let native = reader.GetNativeMediaType(VIDEO, 0)?;
            let rate = native.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(60 << 32 | 1);
            let fps = ((rate >> 32) as f64 / (rate as u32).max(1) as f64).round().clamp(1.0, 120.0) as u32;
            let packed = native.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let size = fit_inside(((packed >> 32) as u32, packed as u32), max);
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            kind.SetUINT64(&MF_MT_FRAME_SIZE, (size.0 as u64) << 32 | size.1 as u64)?;
            reader.SetCurrentMediaType(VIDEO, None, &kind)?;
            let length = reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?;
            let length = u64::try_from(&length).unwrap_or(0) as i64;
            Ok(Frames { reader, size, length, fps, waiting: None })
        }
    }

    /// Goes to the last key frame at or before `at`: frames before `at` may still come first.
    pub fn seek(&mut self, at: i64) -> Result<()> {
        self.go(at.max(0))?;
        // Asked for a place before the second key frame, Windows goes to that one and not back to
        // the first (seen on Windows 11 26300).
        if at > 0 && self.waiting.as_ref().is_none_or(|w| w.0 > at + SECOND / 120) {
            self.go(0)?;
        }
        Ok(())
    }

    /// Sends the reader to `at` and reads the first frame it gives there.
    fn go(&mut self, at: i64) -> Result<()> {
        self.waiting = None;
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at))? };
        while let Some((time, sample)) = self.sample()? {
            if let Some(sample) = sample {
                self.waiting = Some((time, sample));
                break;
            }
        }
        Ok(())
    }

    /// The frame shown at `at`, reading on from where it is; `None` if that's still the last one
    /// given. Only the one that's wanted is turned into a picture.
    pub fn forward(&mut self, at: i64) -> Result<Option<RgbaImage>> {
        let mut due = None;
        loop {
            let (time, sample) = match self.waiting.take() {
                Some(w) => w,
                None => match self.sample()? {
                    None => break,
                    Some((_, None)) => continue,
                    Some((time, Some(sample))) => (time, sample),
                },
            };
            // Half a frame at 60 fps: `at` may have been rounded.
            if time > at + SECOND / 120 {
                self.waiting = Some((time, sample));
                break;
            }
            due = Some(sample);
        }
        due.map(|s| picture(&s, self.size)).transpose()
    }

    /// The frame shown at `at`, wherever that is.
    pub fn at(&mut self, at: i64) -> Result<Option<RgbaImage>> {
        self.seek(at)?;
        if let Some(p) = self.forward(at)? {
            return Ok(Some(p));
        }
        // Before the first one: that one then.
        self.waiting.as_ref().map(|(_, s)| picture(s, self.size)).transpose()
    }

    #[allow(clippy::type_complexity)]
    fn sample(&mut self) -> Result<Option<(i64, Option<IMFSample>)>> {
        let (mut flags, mut at, mut sample) = (0, 0, None);
        unsafe { self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))? };
        if sample.is_none() && flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Ok(None);
        }
        Ok(Some((at, sample)))
    }

}

/// An RGB32 sample's pixels.
pub(crate) fn picture(sample: &IMFSample, (w, h): (u32, u32)) -> Result<RgbaImage> {
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut data, mut len) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut len))?;
            let from = std::slice::from_raw_parts(data, len as usize);
            let mut pixels: Vec<[u8; 4]> = Vec::with_capacity((w * h) as usize);
            pixels.extend(from.as_chunks::<4>().0.iter().take((w * h) as usize).map(|p| [p[2], p[1], p[0], 255]));
            buffer.Unlock()?;
            // Less than a whole picture: the rest is black.
            pixels.resize((w * h) as usize, [0, 0, 0, 255]);
            Ok(RgbaImage::from_raw(w, h, pixels.into_flattened()).expect("just that size"))
        }
}

const SOUND: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

/// Reads a video's sound in order, from wherever it was last sent to.
pub struct Sounds {
    reader: IMFSourceReader,
    /// Where what's given next starts, in sound frames.
    position: i64,
}

impl Sounds {
    /// `None` if the video has no sound.
    pub fn open(path: &Path) -> Option<Sounds> {
        start_media_foundation().ok()?;
        unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None).ok()?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).ok()?;
            reader.SetStreamSelection(SOUND, true).ok()?;
            let kind = MFCreateMediaType().ok()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).ok()?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float).ok()?;
            kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).ok()?;
            kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE).ok()?;
            reader.SetCurrentMediaType(SOUND, None, &kind).ok()?;
            Some(Sounds { reader, position: 0 })
        }
    }

    pub fn seek(&mut self, at: i64) -> Result<()> {
        self.position = in_frames(at.max(0));
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at.max(0))) }
    }

    /// The sound that follows, with silence where there's none; `None` at the end.
    pub fn read(&mut self) -> Result<Option<Vec<Frame>>> {
        loop {
            let (mut flags, mut at, mut sample) = (0, 0, None);
            unsafe { self.reader.ReadSample(SOUND, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))? };
            let Some(sample) = sample else {
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    return Ok(None);
                }
                continue;
            };
            let mut frames = unsafe {
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut data, mut len) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut data, None, Some(&mut len))?;
                let frames = std::slice::from_raw_parts(data as *const Frame, len as usize / size_of::<Frame>()).to_vec();
                buffer.Unlock()?;
                frames
            };
            let from = in_frames(at);
            // Rounding moves a packet by a frame now and then: only real gaps count.
            let off = if (from - self.position).abs() <= 4 { 0 } else { from - self.position };
            if off < 0 {
                frames.drain(..(-off as usize).min(frames.len()));
            } else if off > 0 {
                frames.splice(0..0, std::iter::repeat_n([0.0; 2], off as usize));
            }
            if !frames.is_empty() {
                self.position += frames.len() as i64;
                return Ok(Some(frames));
            }
        }
    }
}

fn in_frames(at: i64) -> i64 {
    (at as i128 * RATE as i128 / SECOND as i128) as i64
}

/// `size` made smaller, if need be, to fit in `max`, with even sides.
pub fn fit_inside(size: (u32, u32), max: (u32, u32)) -> (u32, u32) {
    let scale = (max.0 as f64 / size.0 as f64).min(max.1 as f64 / size.1 as f64).min(1.0);
    let side = |n: u32| ((n as f64 * scale / 2.0).round() as u32 * 2).max(2);
    (side(size.0), side(size.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_their_shape_and_never_grow() {
        assert_eq!(fit_inside((1920, 1080), (480, 480)), (480, 270));
        assert_eq!(fit_inside((1080, 1920), (480, 480)), (270, 480));
        assert_eq!(fit_inside((320, 180), (480, 480)), (320, 180));
        assert_eq!(fit_inside((4000, 64), (400, 400)), (400, 6));
    }
}
