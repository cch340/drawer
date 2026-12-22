//! What the pointer did during a recording, kept beside the video (`<name>.track.json`) when it's
//! to be polished: where it was, what it looked like, the clicks, and the shortcuts pressed.
//! Times are milliseconds into the video; places are pixels in it.

use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    pub version: u32,
    /// The video's size.
    pub width: u32,
    pub height: u32,
    /// The screen's scale: the pointer was drawn this much bigger than at 100%.
    pub scale: f32,
    pub shapes: Vec<Shape>,
    pub moves: Vec<Move>,
    pub clicks: Vec<Click>,
    pub keys: Vec<Keys>,
}

/// A pointer shape: an arrow, a hand, a text cursor.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shape {
    /// As a PNG, in hexadecimal.
    pub png: String,
    /// The point that clicks, in the PNG's pixels.
    pub hotspot: (f32, f32),
    /// How wide it was on the screen, in pixels (the PNG may be sharper).
    pub width: f32,
}

/// The pointer at one moment: time, place, and the shape's number (`-1`: hidden).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Move(pub f32, pub f32, pub f32, pub i32);

/// A mouse button going down: time, place, and when it was let go.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Click(pub f32, pub f32, pub f32, pub f32);

/// A shortcut: time, and its keys ("Ctrl+C").
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Keys(pub f32, pub String);

pub fn beside(video: &Path) -> PathBuf {
    video.with_extension("track.json")
}

impl Track {
    pub fn load(video: &Path) -> Option<Track> {
        let track: Track = serde_json::from_str(&std::fs::read_to_string(beside(video)).ok()?).ok()?;
        (track.version == 1 && track.width > 0 && track.height > 0).then_some(track)
    }

    pub fn save(&self, video: &Path) -> io::Result<()> {
        std::fs::write(beside(video), serde_json::to_string(self).map_err(io::Error::other)?)
    }

    /// Adds where the pointer is, unless it hasn't moved: then only its last moment there is
    /// kept, so a still pointer doesn't fill the file and doesn't drift either.
    pub fn moved(&mut self, m: Move) {
        let n = self.moves.len();
        let same = |a: &Move, b: &Move| (a.1, a.2, a.3) == (b.1, b.2, b.3);
        if n >= 2 && same(&self.moves[n - 1], &m) && same(&self.moves[n - 2], &m) {
            self.moves[n - 1].0 = m.0;
        } else {
            self.moves.push(m);
        }
    }
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u8>> = text.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect();
    let digits = digits?;
    digits.len().is_multiple_of(2).then(|| digits.chunks(2).map(|p| p[0] << 4 | p[1]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_pointer_is_two_moments() {
        let mut t = Track::default();
        for i in 0..100 {
            t.moved(Move(i as f32, 5.0, 5.0, 0));
        }
        t.moved(Move(100.0, 6.0, 5.0, 0));
        assert_eq!(t.moves, [Move(0.0, 5.0, 5.0, 0), Move(99.0, 5.0, 5.0, 0), Move(100.0, 6.0, 5.0, 0)]);
    }

    #[test]
    fn saved_beside_the_video() {
        let dir = std::env::temp_dir().join("screenmark-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join(format!("track {}.mp4", std::process::id()));
        let shape = Shape { png: to_hex(&[0, 127, 255]), hotspot: (1.0, 2.0), width: 32.0 };
        let t = Track { version: 1, width: 640, height: 480, scale: 1.5, shapes: vec![shape], moves: vec![Move(1.0, 2.0, 3.0, 0)], clicks: vec![Click(4.0, 5.0, 6.0, 7.0)], keys: vec![Keys(8.0, "Ctrl+C".into())] };
        t.save(&video).unwrap();
        assert_eq!(Track::load(&video), Some(t));
        assert_eq!(from_hex("007fFF"), Some(vec![0, 127, 255]));
        assert_eq!((from_hex("0"), from_hex("zz")), (None, None));
        std::fs::remove_file(beside(&video)).unwrap();
        assert_eq!(Track::load(&video), None);
    }
}
