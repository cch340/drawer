//! Puts the sound sources on the recording's own timeline and mixes them.
//!
//! Two things would otherwise pull sound away from the picture. The PC's sound only arrives
//! while something plays, so its gaps have to be filled with silence. And a sound card's
//! "48,000 a second" is by its own crystal, a little off from Windows' clock: enough to be a
//! tenth of a second out after half an hour. Each packet's timestamp shows the difference, and
//! the packet is made one frame longer or shorter until it's gone, which can't be heard.

use std::collections::VecDeque;

pub const RATE: u32 = 48_000;
/// Left and right.
pub type Frame = [f32; 2];

/// Further off than this (50 ms) isn't drift but a gap, or sound that came too late.
const GAP: f64 = RATE as f64 * 0.05;
/// How far off (1 ms) before a packet is stretched.
const TOLERANCE: f64 = RATE as f64 * 0.001;

#[derive(Default)]
struct Track {
    /// What's not been taken yet. Its first frame is the mixer's `taken`.
    waiting: VecDeque<Frame>,
    /// The next packet doesn't follow on from the last: place it by its timestamp.
    fresh: Option<bool>,
    /// How late the packets are against what's been written, averaged.
    drift: f64,
    /// Frames added (or, below zero, left out) to keep in step.
    adjusted: i64,
}

pub struct Mixer {
    tracks: Vec<Track>,
    /// Frames of the recording taken so far.
    taken: u64,
}

impl Mixer {
    pub fn new(tracks: usize) -> Self {
        Mixer { tracks: (0..tracks).map(|_| Track::default()).collect(), taken: 0 }
    }

    /// Adds a packet that was heard `at` (in frames from the start of the recording).
    pub fn push(&mut self, track: usize, at: f64, packet: &[Frame]) {
        let taken = self.taken;
        let track = &mut self.tracks[track];
        let written = taken + track.waiting.len() as u64;
        let off = at - written as f64;
        if track.fresh.unwrap_or(true) || off.abs() > GAP {
            track.fresh = Some(false);
            track.drift = 0.0;
            let off = off.round() as i64;
            if off >= 0 {
                track.waiting.extend(std::iter::repeat_n([0.0; 2], off as usize));
                track.waiting.extend(packet);
            } else {
                track.waiting.extend(packet.iter().skip(off.unsigned_abs() as usize));
            }
            return;
        }
        track.drift += (off - track.drift) * 0.05;
        let change = if track.drift > TOLERANCE { 1 } else if track.drift < -TOLERANCE { -1 } else { 0 };
        if change == 0 || packet.len() < 32 {
            track.waiting.extend(packet);
            return;
        }
        track.drift -= change as f64;
        track.adjusted += change;
        let len = (packet.len() as i64 + change) as usize;
        let step = (packet.len() - 1) as f64 / (len - 1) as f64;
        track.waiting.extend((0..len).map(|i| {
            let x = i as f64 * step;
            let (a, part) = (x as usize, x.fract() as f32);
            let (a, b) = (packet[a.min(packet.len() - 1)], packet[(a + 1).min(packet.len() - 1)]);
            [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part]
        }));
    }

    /// Everything up to `until` (frames from the start), mixed, with silence where a source had
    /// nothing. Sound for this stretch that comes later is left out.
    pub fn take(&mut self, until: u64) -> Vec<Frame> {
        let count = until.saturating_sub(self.taken) as usize;
        let mut mixed = vec![[0.0f32; 2]; count];
        for track in &mut self.tracks {
            let have = track.waiting.len().min(count);
            for (out, frame) in mixed.iter_mut().zip(track.waiting.drain(..have)) {
                out[0] += frame[0];
                out[1] += frame[1];
            }
            if have < count {
                track.fresh = Some(true);
            }
        }
        self.taken += count as u64;
        mixed
    }

    pub fn taken(&self) -> u64 {
        self.taken
    }

    /// For each source, the frames added or left out to keep it in step.
    pub fn adjusted(&self) -> Vec<i64> {
        self.tracks.iter().map(|t| t.adjusted).collect()
    }
}

pub fn to_pcm16(frames: &[Frame]) -> Vec<u8> {
    frames.iter().flatten().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(value: f32, len: usize) -> Vec<Frame> {
        vec![[value; 2]; len]
    }

    #[test]
    fn gaps_are_silent_and_sources_add_up() {
        let mut m = Mixer::new(2);
        m.push(0, 100.0, &packet(0.25, 100));
        m.push(1, 150.0, &packet(0.5, 100));
        let out = m.take(300);
        assert_eq!(out.len(), 300);
        for (at, value) in [(0, 0.0), (99, 0.0), (100, 0.25), (149, 0.25), (150, 0.75), (199, 0.75), (200, 0.5), (249, 0.5), (250, 0.0)] {
            assert_eq!(out[at][0], value, "frame {at}");
        }
    }

    #[test]
    fn late_sound_keeps_its_place() {
        let mut m = Mixer::new(1);
        m.take(1000);
        // Half of it belongs to what's gone.
        m.push(0, 900.0, &packet(0.5, 200));
        let out = m.take(1200);
        assert_eq!((out[0][0], out[99][0], out[100][0]), (0.5, 0.5, 0.0));
        // All of it does.
        m.push(0, 1000.0, &packet(0.5, 100));
        assert!(m.take(1300).iter().all(|f| f[0] == 0.0));
    }

    #[test]
    fn sound_after_a_silence_is_placed_by_its_time() {
        let mut m = Mixer::new(1);
        m.push(0, 0.0, &packet(0.5, 480));
        m.take(48_000);
        m.push(0, 48_010.0, &packet(0.5, 480));
        let out = m.take(48_490);
        assert_eq!((out[9][0], out[10][0], out[489][0]), (0.0, 0.5, 0.5));
    }

    /// Half an hour from sound cards whose clocks are off by more than any real one's, with
    /// timestamps that jitter: a click at the end is still where it belongs.
    #[test]
    fn half_an_hour_stays_in_step() {
        for off_by in [-300e-6, -40e-6, 0.0, 40e-6, 300e-6] {
            let mut m = Mixer::new(1);
            let packets = 30 * 60 * 100;
            let real = 480.0 / (1.0 + off_by);
            let mut worst = 0.0f64;
            for i in 0..packets {
                let at = i as f64 * real;
                let jitter = ((i * 7919) % 97) as f64 - 48.0;
                m.push(0, at + jitter, &packet(0.0, 480));
                let written = m.taken + m.tracks[0].waiting.len() as u64;
                worst = worst.max((written as f64 - (at + real)).abs());
                m.take((at as u64).saturating_sub(9600));
            }
            // 3 ms: a fifth of a frame of video.
            assert!(worst < RATE as f64 * 0.003, "{off_by}: {worst} frames off");
        }
    }

    #[test]
    fn stretching_leaves_the_sound_as_it_was() {
        let mut m = Mixer::new(1);
        let tone = |i: usize| (i as f32 * 0.05).sin() * 0.5;
        // Two milliseconds late throughout: made up for one frame at a time.
        for p in 0..200 {
            let packet: Vec<Frame> = (0..480).map(|i| [tone(p * 480 + i); 2]).collect();
            m.push(0, if p == 0 { 0.0 } else { (p * 480 + 96) as f64 }, &packet);
        }
        assert!(m.adjusted()[0] > 20, "{:?}", m.adjusted());
        let out = m.take(90_000);
        let jump = out.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
        assert!(jump < 0.05, "a click of {jump}");
    }

    #[test]
    fn loud_sound_is_limited() {
        assert_eq!(to_pcm16(&[[1.8, -1.8]]), [i16::MAX.to_le_bytes(), (-i16::MAX).to_le_bytes()].concat());
    }
}
