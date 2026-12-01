//! The shutter sound. Windows has no built-in camera shutter, so the click is made in code:
//! two short, filtered noise bursts. Played from memory, without blocking.

/// 44.1 kHz mono 16-bit WAV, 120 ms long.
pub fn shutter_wav() -> Vec<u8> {
    const RATE: usize = 44_100;
    let samples = RATE * 120 / 1000; // 5292
    let mut seed: u32 = 0x1234_5678;
    let mut noise = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
    };
    let mut pcm = vec![0f32; samples];
    for start_ms in [0usize, 45] {
        let start = RATE * start_ms / 1000;
        let mut filtered = 0f32;
        for (i, slot) in pcm[start..].iter_mut().enumerate() {
            let t = i as f32 / RATE as f32;
            filtered += 0.35 * (noise() - filtered);
            *slot += filtered * 0.5 * (-t / 0.006).exp() * 2.5;
        }
    }
    let data: Vec<u8> = pcm
        .iter()
        .flat_map(|s| ((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes())
        .collect();
    let mut wav = Vec::with_capacity(44 + data.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&(RATE as u32).to_le_bytes());
    wav.extend_from_slice(&(RATE as u32 * 2).to_le_bytes()); // bytes per second
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    wav
}

pub fn play_shutter() {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    static WAV: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let wav = WAV.get_or_init(shutter_wav);
    unsafe {
        let _ = PlaySoundW(windows::core::PCWSTR(wav.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutter_is_a_valid_wav() {
        let w = shutter_wav();
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(w.len(), 44 + 5292 * 2);
        assert_eq!(shutter_wav(), w);
    }

    #[test]
    fn shutter_is_loudest_at_the_start_of_each_burst() {
        let w = shutter_wav();
        let sample = |i: usize| i16::from_le_bytes([w[44 + i * 2], w[45 + i * 2]]).unsigned_abs();
        let early: u32 = (0..200).map(|i| sample(i) as u32).sum();
        let late: u32 = (1700..1900).map(|i| sample(i) as u32).sum(); // 38–43 ms: first burst has faded
        let second: u32 = (1990..2190).map(|i| sample(i) as u32).sum(); // 45 ms: second burst
        assert!(early > late * 4 && second > late * 4, "{early} {late} {second}");
    }
}
