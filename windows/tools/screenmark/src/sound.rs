//! The sound: what the PC plays (WASAPI loopback) or the microphone, always as 48 kHz stereo,
//! each packet stamped with when it was heard. It follows the default device: when that changes
//! or is unplugged, it carries on with the new one.

use crate::clock;
use crate::mixer::{Frame, RATE};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc::Sender};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Computer,
    Microphone,
}

pub struct Packet {
    pub track: usize,
    /// When its first frame was heard ([`clock`]).
    pub at: i64,
    pub frames: Vec<Frame>,
}

pub fn stereo_float() -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
        nChannels: 2,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 8,
        nBlockAlign: 8,
        wBitsPerSample: 32,
        cbSize: 0,
    }
}

pub fn default_device(flow: EDataFlow) -> windows::core::Result<(IMMDevice, String)> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(flow, eConsole)?;
        let id = device.GetId()?;
        let name = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as _));
        Ok((device, name))
    }
}

struct Listening {
    client: IAudioClient,
    packets: IAudioCaptureClient,
    device: String,
}

impl Source {
    fn flow(self) -> EDataFlow {
        if self == Source::Computer { eRender } else { eCapture }
    }

    fn listen(self) -> windows::core::Result<Listening> {
        let (device, name) = default_device(self.flow())?;
        // Windows converts from whatever the device uses.
        let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if self == Source::Computer {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        }
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, clock::SECOND / 5, 0, &stereo_float(), None)?;
            let packets = client.GetService()?;
            client.Start()?;
            Ok(Listening { client, packets, device: name })
        }
    }
}

impl Listening {
    fn read(&self, track: usize, to: &Sender<Packet>) -> windows::core::Result<()> {
        unsafe {
            while self.packets.GetNextPacketSize()? > 0 {
                let (mut data, mut count, mut flags, mut at) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                self.packets.GetBuffer(&mut data, &mut count, &mut flags, None, Some(&mut at))?;
                let frames = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    vec![[0.0; 2]; count as usize]
                } else {
                    std::slice::from_raw_parts(data as *const Frame, count as usize).to_vec()
                };
                self.packets.ReleaseBuffer(count)?;
                // Without a time of its own it can't be placed; the mixer fills the gap.
                if flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 == 0 {
                    let _ = to.send(Packet { track, at: at as i64, frames });
                }
            }
        }
        Ok(())
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

/// Listens on a thread of its own until `stop` is set. With no device it waits for one: a
/// recording shouldn't fail because the headset is off.
pub fn listen(source: Source, track: usize, to: Sender<Packet>, stop: Arc<AtomicBool>) -> JoinHandle<()> {
    std::thread::Builder::new()
        .name(format!("screenmark {source:?}"))
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut listening = source.listen().ok();
            let mut checked = clock::now();
            while !stop.load(Ordering::Relaxed) {
                if listening.as_ref().is_some_and(|l| l.read(track, &to).is_err()) {
                    listening = None;
                }
                if clock::now() - checked > clock::SECOND {
                    checked = clock::now();
                    let current = default_device(source.flow()).map(|(_, name)| name).ok();
                    if listening.as_ref().map(|l| &l.device) != current.as_ref() {
                        listening = source.listen().ok();
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            if let Some(l) = &listening {
                let _ = l.read(track, &to);
            }
        })
        .expect("threads can be made")
}
