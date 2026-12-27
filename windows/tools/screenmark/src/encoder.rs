//! The file: H.264 and AAC in an MP4, through Media Foundation's sink writer, on the graphics
//! card's encoder when it has one.
//!
//! While recording it's a fragmented MP4, which plays up to its last fragment even if Drawer or
//! the PC goes down. [`crate::mp4::copy`] then turns it into an ordinary one (nothing is encoded
//! again), which every app can open and jump around in.

use crate::clock::SECOND;
use crate::mixer::{Frame, RATE, to_pcm16};
use crate::screen::Gpu;
use std::path::Path;
use std::sync::OnceLock;
use windows::Win32::Graphics::Direct3D11::{D3D11_BIND_RENDER_TARGET, ID3D11Texture2D};
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{GUID, HSTRING, Interface, Result};

pub fn start_media_foundation() -> Result<()> {
    static STARTED: OnceLock<Result<()>> = OnceLock::new();
    STARTED.get_or_init(|| unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }).clone()
}

pub(crate) fn attributes(count: u32) -> Result<IMFAttributes> {
    let mut a = None;
    unsafe { MFCreateAttributes(&mut a, count)? };
    Ok(a.expect("no error"))
}

fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

#[derive(Clone, Copy, Debug)]
pub struct VideoFormat {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    /// Bits a second.
    pub bitrate: u32,
}

/// Bits a second for `per_pixel` bits to each pixel, at 30 frames.
pub fn bitrate((w, h): (u32, u32), fps: u32, per_pixel: f64) -> f64 {
    // 60 frames need less than twice what 30 do: they differ less from each other.
    w as f64 * h as f64 * 30.0 * (fps as f64 / 30.0).powf(0.6) * per_pixel
}

/// The sound of a recording, in bytes a second: 192 kbit/s, the most the encoder does. It also
/// does 12,000, 16,000 and 20,000.
pub const SOUND: u32 = 24_000;

impl VideoFormat {
    /// For recordings: screens are mostly still and sharp, so the bitrate is about small text
    /// staying readable while something scrolls.
    pub fn screen(w: u32, h: u32, fps: u32) -> VideoFormat {
        VideoFormat { w, h, fps, bitrate: bitrate((w, h), fps, 0.1).clamp(1_500_000.0, 60_000_000.0) as u32 }
    }

    fn media_type(&self, kind: &GUID) -> Result<IMFMediaType> {
        unsafe {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, kind)?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, pair(self.w, self.h))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, pair(self.fps, 1))?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
            t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
            t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
            t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
            t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
            Ok(t)
        }
    }
}

fn sound_type(kind: &GUID, bytes_a_second: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, kind)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_a_second)?;
        Ok(t)
    }
}

/// Pictures that can be on their way to the encoder.
const POOL: u32 = 16;

pub struct Encoder {
    writer: IMFSinkWriter,
    frames: IMFVideoSampleAllocatorEx,
    /// Says how many of `frames` are free.
    free: IMFVideoSampleAllocatorCallback,
    video: u32,
    sound: Option<u32>,
    fps: u32,
    sound_written: u64,
    /// The last frame, and its number. It's kept until the next one is there, because it lasts
    /// until that one: the file has no other way to say that frames are missing in between.
    last: Option<(IMFSample, i64)>,
    /// The encoder's name when it's the graphics card's.
    pub hardware: Option<String>,
}

impl Encoder {
    /// `sound`: its bytes a second, if there's any.
    pub fn new(gpu: &Gpu, path: &Path, format: VideoFormat, sound: Option<u32>, hardware: bool) -> Result<Encoder> {
        start_media_foundation()?;
        unsafe {
            let (mut token, mut manager) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager: IMFDXGIDeviceManager = manager.expect("no error");
            manager.ResetDevice(&gpu.device, token)?;

            let options = attributes(4)?;
            options.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hardware as u32)?;
            // The recorder paces itself, and leaves out a frame rather than wait.
            options.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            options.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &manager)?;
            options.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_FMPEG4)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &options)?;

            let out = format.media_type(&MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, format.bitrate)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            // A whole picture every two seconds: that's how finely a trim can cut.
            out.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, format.fps * 2)?;
            let video = writer.AddStream(&out)?;
            let input = format.media_type(&MFVideoFormat_NV12)?;
            writer.SetInputMediaType(video, &input, None)?;

            let sound = if let Some(rate) = sound {
                let stream = writer.AddStream(&sound_type(&MFAudioFormat_AAC, rate)?)?;
                let pcm = sound_type(&MFAudioFormat_PCM, RATE * 4)?;
                pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                writer.SetInputMediaType(stream, &pcm, None)?;
                Some(stream)
            } else {
                None
            };

            let mut frames: Option<IMFVideoSampleAllocatorEx> = None;
            MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut frames as *mut _ as *mut _)?;
            let frames = frames.expect("no error");
            frames.SetDirectXManager(&manager)?;
            let how = attributes(2)?;
            how.SetUINT32(&MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET.0 as u32)?;
            how.SetUINT32(&MF_SA_D3D11_USAGE, 0)?;
            frames.InitializeSampleAllocatorEx(POOL, POOL, &how, &input)?;
            let free = frames.cast()?;

            writer.BeginWriting()?;
            let hardware = writer.cast::<IMFSinkWriterEx>().ok().and_then(|w| hardware_name(&w, video));
            Ok(Encoder { writer, frames, free, video, sound, fps: format.fps, sound_written: 0, last: None, hardware })
        }
    }

    /// Adds frame number `index`, drawn by `draw` into the texture it's given. `false` if the
    /// encoder is too far behind, and the frame was left out.
    pub fn frame(&mut self, index: i64, draw: impl FnOnce(&ID3D11Texture2D, u32) -> Result<()>) -> Result<bool> {
        unsafe {
            // With none free it would wait a second for one. The encoder may be waiting for sound
            // from the same thread by then, and neither would ever go on.
            if self.free.GetFreeSampleCount()? <= 0 {
                return Ok(false);
            }
            let sample = match self.frames.AllocateSample() {
                Ok(sample) => sample,
                Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => return Ok(false),
                Err(e) => return Err(e),
            };
            let buffer = sample.GetBufferByIndex(0)?;
            let surface: IMFDXGIBuffer = buffer.cast()?;
            let mut texture: Option<ID3D11Texture2D> = None;
            surface.GetResource(&ID3D11Texture2D::IID, &mut texture as *mut _ as *mut _)?;
            draw(texture.as_ref().expect("no error"), surface.GetSubresourceIndex()?)?;
            buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            self.write_last(index)?;
            self.last = Some((sample, index));
        }
        Ok(true)
    }

    /// Writes the last frame, which lasts until number `next`.
    fn write_last(&mut self, next: i64) -> Result<()> {
        let Some((sample, index)) = self.last.take() else { return Ok(()) };
        let at = |i: i64| i * SECOND / self.fps as i64;
        unsafe {
            sample.SetSampleTime(at(index))?;
            sample.SetSampleDuration(at(next) - at(index))?;
            self.writer.WriteSample(self.video, &sample)
        }
    }

    /// Adds the sound that follows what's been added.
    pub fn sound(&mut self, frames: &[Frame]) -> Result<()> {
        let (Some(stream), false) = (self.sound, frames.is_empty()) else { return Ok(()) };
        let pcm = to_pcm16(frames);
        let at = |frames: u64| (frames as i128 * SECOND as i128 / RATE as i128) as i64;
        let after = self.sound_written + frames.len() as u64;
        unsafe {
            let buffer = MFCreateMemoryBuffer(pcm.len() as u32)?;
            let mut data = std::ptr::null_mut();
            buffer.Lock(&mut data, None, None)?;
            std::ptr::copy_nonoverlapping(pcm.as_ptr(), data, pcm.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(pcm.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(at(self.sound_written))?;
            sample.SetSampleDuration(at(after) - at(self.sound_written))?;
            self.writer.WriteSample(stream, &sample)?;
        }
        self.sound_written = after;
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        if let Some((_, index)) = self.last {
            self.write_last(index + 1)?;
        }
        unsafe { self.writer.Finalize() }
    }
}

fn hardware_name(writer: &IMFSinkWriterEx, stream: u32) -> Option<String> {
    for i in 0.. {
        let (mut kind, mut transform) = (GUID::zeroed(), None);
        unsafe {
            writer.GetTransformForStream(stream, i, Some(&mut kind), &mut transform).ok()?;
            if kind != MFT_CATEGORY_VIDEO_ENCODER {
                continue;
            }
            let about = transform?.GetAttributes().ok()?;
            about.GetStringLength(&MFT_ENUM_HARDWARE_URL_Attribute).ok()?;
            let mut name = [0u16; 200];
            let mut len = 0;
            let named = about.GetString(&MFT_FRIENDLY_NAME_Attribute, &mut name, Some(&mut len)).is_ok();
            return Some(if named { String::from_utf16_lossy(&name[..len as usize]) } else { "graphics card".into() });
        }
    }
    None
}
