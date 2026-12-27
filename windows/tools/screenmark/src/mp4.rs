//! Turns a recording as it's written (an MP4 in many pieces, each complete, so that a crash loses
//! only the last) into an ordinary one, without encoding it again, and leaves off its end when
//! asked. Windows can do that too, but its reader ends a file early, without an error, when a
//! piece's header happens to lie across the file's first 256 KB (seen on Windows 11 26300).

use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Frames or packets of sound that follow each other in the file.
const CHUNK_SECONDS: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    offset: u64,
    size: u32,
    duration: u32,
    /// Shown this much after its turn.
    shift: i32,
    /// Can be decoded without those before it.
    key: bool,
}

#[derive(Clone, Debug, Default)]
struct Track {
    id: u32,
    /// `vide` or `soun`.
    kind: [u8; 4],
    /// Units a second.
    scale: u32,
    /// As it is in the file: 16.16.
    size: (u32, u32),
    /// The whole box that says how to decode it.
    format: Vec<u8>,
    /// What a piece doesn't say itself: duration, size, flags.
    usual: (u32, u32, u32),
    samples: Vec<Sample>,
}

fn broken(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// Reads numbers off the front of a box.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or_else(|| broken("a box is cut short"))?;
        self.0 = b;
        Ok(a)
    }

    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().expect("four")))
    }

    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().expect("eight")))
    }

    /// The version and flags most boxes start with.
    fn flags(&mut self) -> io::Result<(u8, u32)> {
        let n = self.u32()?;
        Ok(((n >> 24) as u8, n & 0xFF_FFFF))
    }

    /// The next box inside this one: its name, and what's in it.
    fn next(&mut self) -> io::Result<Option<([u8; 4], &'a [u8])>> {
        if self.0.len() < 8 {
            return Ok(None);
        }
        let mut size = self.u32()? as u64;
        let name = self.take(4)?.try_into().expect("four");
        let mut head = 8;
        if size == 1 {
            (size, head) = (self.u64()?, 16);
        } else if size == 0 {
            size = self.0.len() as u64 + 8;
        }
        let inside = size.checked_sub(head).ok_or_else(|| broken("a box has no size"))?;
        Ok(Some((name, self.take(usize::try_from(inside).map_err(|_| broken("a box is too big"))?)?)))
    }
}

/// What's in the first box called `path[0]`, in it the first called `path[1]`, and so on.
fn find<'a>(mut data: &'a [u8], path: &[&[u8; 4]]) -> io::Result<Option<&'a [u8]>> {
    for name in path {
        let mut boxes = Bytes(data);
        loop {
            match boxes.next()? {
                Some((n, inside)) if n == **name => {
                    data = inside;
                    break;
                }
                Some(_) => {}
                None => return Ok(None),
            }
        }
    }
    Ok(Some(data))
}

fn need<'a>(data: &'a [u8], path: &[&[u8; 4]]) -> io::Result<&'a [u8]> {
    find(data, path)?.ok_or_else(|| broken("a box is missing"))
}

/// A list of `u32`s after a count, `each` to an entry.
fn list(data: &[u8], each: usize) -> io::Result<Vec<Vec<u32>>> {
    let mut b = Bytes(data);
    b.flags()?;
    let count = b.u32()? as usize;
    if count.saturating_mul(each * 4) > b.0.len() {
        return Err(broken("a list is cut short"));
    }
    (0..count).map(|_| (0..each).map(|_| b.u32()).collect()).collect()
}

fn read_track(trak: &[u8]) -> io::Result<Track> {
    if let Some(edits) = find(trak, &[b"edts", b"elst"])? {
        // Only "all of it, from the start" is understood.
        let mut b = Bytes(edits);
        let (version, _) = b.flags()?;
        let count = b.u32()?;
        let from = if version == 1 { (b.u64()?, b.u64()?).1 } else { (b.u32()?, b.u32()?).1 as u64 };
        if count != 1 || from != 0 {
            return Err(broken("it has been edited"));
        }
    }
    let mut track = Track::default();
    let mut b = Bytes(need(trak, &[b"tkhd"])?);
    let long = b.flags()?.0 == 1;
    b.take(if long { 16 } else { 8 })?;
    track.id = b.u32()?;
    b.take(if long { 12 } else { 8 } + 16)?;
    let matrix = b.take(36)?;
    if matrix[..4] != 0x1_0000u32.to_be_bytes() || matrix[16..20] != 0x1_0000u32.to_be_bytes() {
        // The copy wouldn't say so.
        return Err(broken("it's filmed sideways"));
    }
    track.size = (b.u32()?, b.u32()?);
    let mut b = Bytes(need(trak, &[b"mdia", b"mdhd"])?);
    let long = b.flags()?.0 == 1;
    b.take(if long { 16 } else { 8 })?;
    track.scale = b.u32()?.max(1);
    let mut b = Bytes(need(trak, &[b"mdia", b"hdlr"])?);
    b.take(8)?;
    track.kind = b.take(4)?.try_into().expect("four");
    let table = need(trak, &[b"mdia", b"minf", b"stbl"])?;
    track.format = need(table, &[b"stsd"])?.to_vec();

    // An ordinary file's samples.
    let sizes = {
        let mut b = Bytes(need(table, &[b"stsz"])?);
        b.flags()?;
        let (all, count) = (b.u32()?, b.u32()? as usize);
        if all > 0 { vec![all; count] } else { (0..count).map(|_| b.u32()).collect::<io::Result<Vec<_>>>()? }
    };
    if sizes.is_empty() {
        return Ok(track);
    }
    let chunks: Vec<u64> = match find(table, &[b"stco"])? {
        Some(b) => list(b, 1)?.into_iter().map(|c| c[0] as u64).collect(),
        None => list(need(table, &[b"co64"])?, 2)?.into_iter().map(|c| (c[0] as u64) << 32 | c[1] as u64).collect(),
    };
    let runs = list(need(table, &[b"stsc"])?, 3)?;
    let spread = |b: Option<&[u8]>| -> io::Result<Vec<u32>> {
        let mut out = Vec::new();
        for entry in b.map_or(Ok(Vec::new()), |b| list(b, 2))? {
            out.extend(std::iter::repeat_n(entry[1], (entry[0] as usize).min(sizes.len())));
        }
        Ok(out)
    };
    let (durations, shifts) = (spread(find(table, &[b"stts"])?)?, spread(find(table, &[b"ctts"])?)?);
    let keys = find(table, &[b"stss"])?.map(|b| list(b, 1)).transpose()?;
    let mut sizes = sizes.into_iter().enumerate();
    'all: for (c, start) in chunks.iter().enumerate() {
        let run = runs.iter().rev().find(|r| r[0] as usize <= c + 1).ok_or_else(|| broken("a chunk has no samples"))?;
        let mut offset = *start;
        for _ in 0..run[1] {
            let Some((i, size)) = sizes.next() else { break 'all };
            let duration = *durations.get(i).or(durations.last()).ok_or_else(|| broken("samples have no length"))?;
            track.samples.push(Sample { offset, size, duration, shift: shifts.get(i).copied().unwrap_or(0) as i32, key: keys.is_none() });
            offset += size as u64;
        }
    }
    for key in keys.into_iter().flatten() {
        if let Some(s) = (key[0] as usize).checked_sub(1).and_then(|i| track.samples.get_mut(i)) {
            s.key = true;
        }
    }
    Ok(track)
}

/// Adds the samples of one piece, whose header (at `at` in the file) is `moof`.
fn read_piece(moof: &[u8], at: u64, tracks: &mut [Track]) -> io::Result<()> {
    let mut boxes = Bytes(moof);
    while let Some((name, traf)) = boxes.next()? {
        if &name != b"traf" {
            continue;
        }
        let mut b = Bytes(need(traf, &[b"tfhd"])?);
        let (_, flags) = b.flags()?;
        let id = b.u32()?;
        let Some(track) = tracks.iter_mut().find(|t| t.id == id) else { continue };
        let base = if flags & 1 != 0 { b.u64()? } else { at };
        if flags & 2 != 0 {
            b.u32()?;
        }
        let mut or = |bit: u32, usual: u32| if flags & bit != 0 { b.u32() } else { Ok(usual) };
        let (duration, size, about) = (or(8, track.usual.0)?, or(0x10, track.usual.1)?, or(0x20, track.usual.2)?);
        let mut offset = base;
        let mut runs = Bytes(traf);
        while let Some((name, run)) = runs.next()? {
            if &name != b"trun" {
                continue;
            }
            let mut b = Bytes(run);
            let (_, flags) = b.flags()?;
            let count = b.u32()?;
            if flags & 1 != 0 {
                offset = base.wrapping_add_signed(b.u32()? as i32 as i64);
            }
            let mut first = if flags & 4 != 0 { Some(b.u32()?) } else { None };
            for _ in 0..count {
                let mut or = |bit: u32, usual: u32| if flags & bit != 0 { b.u32() } else { Ok(usual) };
                let (duration, size, about, shift) = (or(0x100, duration)?, or(0x200, size)?, or(0x400, about)?, or(0x800, 0)? as i32);
                let about = first.take().unwrap_or(about);
                track.samples.push(Sample { offset, size, duration, shift, key: about & 0x1_0000 == 0 });
                offset += size as u64;
            }
        }
    }
    Ok(())
}

/// Everything that's in the file; what was cut off at its end is left out.
fn read(file: &mut File) -> io::Result<Vec<Track>> {
    let all = file.metadata()?.len();
    let mut tracks: Vec<Track> = Vec::new();
    let mut at = 0u64;
    while at + 8 <= all {
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0u8; 16];
        let got = 16.min((all - at) as usize);
        file.read_exact(&mut head[..got])?;
        let name: [u8; 4] = head[4..8].try_into().expect("four");
        let (size, skip) = match u32::from_be_bytes(head[..4].try_into().expect("four")) as u64 {
            0 => (all - at, 8),
            1 => (u64::from_be_bytes(head[8..].try_into().expect("eight")), 16),
            n => (n, 8),
        };
        if size < skip {
            break;
        }
        if &name == b"moov" || &name == b"moof" {
            if at + size > all || size > 1 << 30 {
                break;
            }
            let mut data = vec![0; (size - skip) as usize];
            file.seek(SeekFrom::Start(at + skip))?;
            file.read_exact(&mut data)?;
            if &name == b"moof" {
                read_piece(&data, at, &mut tracks)?;
            } else {
                let mut boxes = Bytes(&data);
                while let Some((name, inside)) = boxes.next()? {
                    if &name == b"trak" {
                        tracks.push(read_track(inside)?);
                    }
                }
                let mut boxes = Bytes(find(&data, &[b"mvex"])?.unwrap_or(&[]));
                while let Some((name, inside)) = boxes.next()? {
                    if &name == b"trex" {
                        let mut b = Bytes(inside);
                        b.flags()?;
                        let id = b.u32()?;
                        b.u32()?;
                        let usual = (b.u32()?, b.u32()?, b.u32()?);
                        tracks.iter_mut().filter(|t| t.id == id).for_each(|t| t.usual = usual);
                    }
                }
            }
        }
        at += size;
    }
    for t in &mut tracks {
        let whole = t.samples.iter().position(|s| s.offset + s.size as u64 > all).unwrap_or(t.samples.len());
        t.samples.truncate(whole);
    }
    tracks.retain(|t| !t.samples.is_empty() && matches!(&t.kind, b"vide" | b"soun"));
    if tracks.iter().any(|t| &t.kind == b"vide") { Ok(tracks) } else { Err(broken("there's no video in it")) }
}

/// When a video's picture and sound start, by its own notes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Starts {
    /// In 100 ns. Below 0 for what was cut off the front but is still in the file.
    pub picture: i64,
    pub sound: i64,
    /// How long the picture goes on, from 0, if it says.
    pub length: Option<i64>,
}

/// Windows leaves out the notes ("edit lists") that say when a video's picture and sound start.
/// Phones' cut videos have them, and those of many other apps.
pub fn starts(path: &Path) -> io::Result<Starts> {
    let mut file = File::open(path)?;
    let (all, mut at) = (file.metadata()?.len(), 0);
    while at + 8 <= all {
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0u8; 16];
        let got = 16.min((all - at) as usize);
        file.read_exact(&mut head[..got])?;
        let (size, skip) = match u32::from_be_bytes(head[..4].try_into().expect("four")) as u64 {
            0 => (all - at, 8),
            1 => (u64::from_be_bytes(head[8..].try_into().expect("eight")), 16),
            n => (n, 8),
        };
        if size < skip || size > all - at {
            break;
        }
        if &head[4..8] == b"moov" && size < 1 << 30 {
            let mut data = vec![0; (size - skip) as usize];
            file.seek(SeekFrom::Start(at + skip))?;
            file.read_exact(&mut data)?;
            return starts_in(&data);
        }
        at += size;
    }
    Err(broken("it doesn't say what's in it"))
}

fn starts_in(moov: &[u8]) -> io::Result<Starts> {
    let scale = |header: &[u8]| -> io::Result<i128> {
        let mut b = Bytes(header);
        let long = b.flags()?.0 == 1;
        b.take(if long { 16 } else { 8 })?;
        Ok(b.u32()?.max(1) as i128)
    };
    let ticks = |n: i128, scale: i128| (n * crate::clock::SECOND as i128 / scale) as i64;
    let whole = scale(need(moov, &[b"mvhd"])?)?;
    let (mut picture, mut sound) = (None, None);
    let mut boxes = Bytes(moov);
    while let Some((name, trak)) = boxes.next()? {
        if &name != b"trak" {
            continue;
        }
        let Some(kind) = find(trak, &[b"mdia", b"hdlr"])?.and_then(|h| h.get(8..12)) else { continue };
        let slot = match kind {
            b"vide" => &mut picture,
            b"soun" => &mut sound,
            _ => continue,
        };
        // Windows plays the first of each.
        if slot.is_some() {
            continue;
        }
        let own = scale(need(trak, &[b"mdia", b"mdhd"])?)?;
        // Frames that wait for a later one move them all back.
        let first = match find(trak, &[b"mdia", b"minf", b"stbl", b"ctts"])? {
            // Only the first few can be shown first.
            Some(b) => {
                let step = find(trak, &[b"mdia", b"minf", b"stbl", b"stts"])?.map(|b| list(b, 2)).transpose()?.and_then(|l| l.first().map(|e| e[1])).unwrap_or(0) as i128;
                let shifts = list(b, 2)?;
                let shifts = shifts.iter().flat_map(|e| std::iter::repeat_n(e[1] as i32 as i128, e[0].min(32) as usize)).take(32);
                shifts.enumerate().map(|(i, s)| i as i128 * step + s).min().unwrap_or(0)
            }
            None => 0,
        };
        let (mut wait, mut skipped, mut long) = (0, None, 0);
        if let Some(edits) = find(trak, &[b"edts", b"elst"])? {
            let mut b = Bytes(edits);
            let (version, _) = b.flags()?;
            for _ in 0..b.u32()? {
                let (lasts, from) = if version == 1 { (b.u64()? as i128, b.u64()? as i64) } else { (b.u32()? as i128, b.u32()? as i32 as i64) };
                b.u32()?;
                long += lasts;
                match (from, skipped) {
                    (-1, None) => wait += lasts,
                    (0.., None) => skipped = Some(from as i128),
                    _ => {}
                }
            }
        }
        *slot = Some((ticks(wait, whole) + ticks(first - skipped.unwrap_or(0), own), Some(ticks(long, whole)).filter(|l| *l > 0)));
    }
    let (picture, length) = picture.ok_or_else(|| broken("there's no video in it"))?;
    Ok(Starts { picture, sound: sound.map_or(0, |s| s.0), length })
}

fn put(out: &mut Vec<u8>, name: &[u8; 4], fill: impl FnOnce(&mut Vec<u8>)) {
    let at = out.len();
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(name);
    fill(out);
    let size = (out.len() - at) as u32;
    out[at..at + 4].copy_from_slice(&size.to_be_bytes());
}

fn n32(out: &mut Vec<u8>, numbers: &[u32]) {
    numbers.iter().for_each(|n| out.extend_from_slice(&n.to_be_bytes()));
}

/// `values` as how many times each comes in a row.
fn in_runs(values: impl Iterator<Item = u32>) -> Vec<[u32; 2]> {
    let mut runs: Vec<[u32; 2]> = Vec::new();
    for v in values {
        match runs.last_mut() {
            Some(r) if r[1] == v => r[0] += 1,
            _ => runs.push([1, v]),
        }
    }
    runs
}

/// Some of a track's samples, one after the other in the file.
struct Chunk {
    track: usize,
    from: usize,
    to: usize,
    /// Where it starts, counted from the first.
    at: u64,
}

/// The samples of all tracks, in turns.
fn chunks(tracks: &[Track]) -> Vec<Chunk> {
    let mut all: Vec<(f64, Chunk)> = Vec::new();
    for (i, t) in tracks.iter().enumerate() {
        let long = (CHUNK_SECONDS * t.scale as f64) as u64;
        let (mut time, mut from, mut start) = (0u64, 0, 0u64);
        for (n, s) in t.samples.iter().enumerate() {
            time += s.duration as u64;
            if time - start >= long || n + 1 == t.samples.len() {
                all.push((start as f64 / t.scale as f64, Chunk { track: i, from, to: n + 1, at: 0 }));
                (from, start) = (n + 1, time);
            }
        }
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.track.cmp(&b.1.track)));
    let mut at = 0;
    all.into_iter()
        .map(|(_, mut c)| {
            c.at = at;
            at += tracks[c.track].samples[c.from..c.to].iter().map(|s| s.size as u64).sum::<u64>();
            c
        })
        .collect()
}

const MATRIX: [u32; 9] = [0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000];
/// The file's own units a second.
const SCALE: u64 = 90_000;

/// The index. `data`: where the first chunk is.
fn index(tracks: &[Track], chunks: &[Chunk], data: u64, wide: bool) -> Vec<u8> {
    let units = |t: &Track| t.samples.iter().map(|s| s.duration as u64).sum::<u64>();
    let length = |t: &Track| units(t) * SCALE / t.scale as u64;
    let longest = tracks.iter().map(length).max().unwrap_or(0);
    let long = |out: &mut Vec<u8>, n: u64| out.extend_from_slice(&n.to_be_bytes());
    let mut out = Vec::new();
    put(&mut out, b"moov", |out| {
        put(out, b"mvhd", |out| {
            n32(out, &[1 << 24, 0, 0, 0, 0, SCALE as u32]);
            long(out, longest);
            n32(out, &[0x1_0000, 0x0100_0000, 0, 0]);
            n32(out, &MATRIX);
            n32(out, &[0, 0, 0, 0, 0, 0, tracks.len() as u32 + 1]);
        });
        for (i, t) in tracks.iter().enumerate() {
            let video = &t.kind == b"vide";
            put(out, b"trak", |out| {
                put(out, b"tkhd", |out| {
                    n32(out, &[1 << 24 | 3, 0, 0, 0, 0, i as u32 + 1, 0]);
                    long(out, length(t));
                    n32(out, &[0, 0, 0, if video { 0 } else { 0x0100_0000 }]);
                    n32(out, &MATRIX);
                    n32(out, &[t.size.0, t.size.1]);
                });
                put(out, b"mdia", |out| {
                    put(out, b"mdhd", |out| {
                        n32(out, &[1 << 24, 0, 0, 0, 0, t.scale]);
                        long(out, units(t));
                        // No language.
                        n32(out, &[0x55C4_0000]);
                    });
                    put(out, b"hdlr", |out| {
                        n32(out, &[0, 0]);
                        out.extend_from_slice(&t.kind);
                        n32(out, &[0, 0, 0]);
                        out.extend_from_slice(if video { b"Video\0" } else { b"Sound\0" });
                    });
                    put(out, b"minf", |out| {
                        if video {
                            put(out, b"vmhd", |out| n32(out, &[1, 0, 0]));
                        } else {
                            put(out, b"smhd", |out| n32(out, &[0, 0]));
                        }
                        put(out, b"dinf", |out| {
                            put(out, b"dref", |out| {
                                n32(out, &[0, 1]);
                                // In this file.
                                put(out, b"url ", |out| n32(out, &[1]));
                            });
                        });
                        put(out, b"stbl", |out| table(out, t, chunks.iter().filter(|c| c.track == i), data, wide));
                    });
                });
            });
        }
    });
    out
}

fn table<'a>(out: &mut Vec<u8>, t: &Track, chunks: impl Iterator<Item = &'a Chunk> + Clone, data: u64, wide: bool) {
    put(out, b"stsd", |out| out.extend_from_slice(&t.format));
    let runs = |out: &mut Vec<u8>, name, version: u32, runs: Vec<[u32; 2]>| {
        put(out, name, |out| {
            n32(out, &[version << 24, runs.len() as u32]);
            runs.iter().for_each(|r| n32(out, r));
        });
    };
    runs(out, b"stts", 0, in_runs(t.samples.iter().map(|s| s.duration)));
    if t.samples.iter().any(|s| s.shift != 0) {
        runs(out, b"ctts", t.samples.iter().any(|s| s.shift < 0) as u32, in_runs(t.samples.iter().map(|s| s.shift as u32)));
    }
    if t.samples.iter().any(|s| !s.key) {
        let keys: Vec<u32> = t.samples.iter().enumerate().filter(|(_, s)| s.key).map(|(i, _)| i as u32 + 1).collect();
        put(out, b"stss", |out| {
            n32(out, &[0, keys.len() as u32]);
            n32(out, &keys);
        });
    }
    let mut counts: Vec<[u32; 3]> = Vec::new();
    for (i, c) in chunks.clone().enumerate() {
        let count = (c.to - c.from) as u32;
        if counts.last().is_none_or(|l| l[1] != count) {
            counts.push([i as u32 + 1, count, 1]);
        }
    }
    put(out, b"stsc", |out| {
        n32(out, &[0, counts.len() as u32]);
        counts.iter().for_each(|c| n32(out, c));
    });
    put(out, b"stsz", |out| {
        n32(out, &[0, 0, t.samples.len() as u32]);
        t.samples.iter().for_each(|s| n32(out, &[s.size]));
    });
    put(out, if wide { b"co64" } else { b"stco" }, |out| {
        n32(out, &[0, chunks.clone().count() as u32]);
        for c in chunks {
            let at = data + c.at;
            if wide { out.extend_from_slice(&at.to_be_bytes()) } else { n32(out, &[at as u32]) }
        }
    });
}

/// Copies the video at `from` into an ordinary one at `to`, up to `end` (in 100 ns), and gives
/// how many frames it has. Its index comes first, so it plays off the web while it loads.
pub fn copy(from: &Path, to: &Path, end: i64) -> io::Result<usize> {
    let mut file = File::open(from)?;
    let mut tracks = read(&mut file)?;
    for t in &mut tracks {
        let end = (end as i128 * t.scale as i128 / 10_000_000) as i64;
        let mut at = 0i64;
        let kept = t.samples.iter().position(|s| {
            let starts = at;
            at += s.duration as i64;
            starts >= end
        });
        t.samples.truncate(kept.unwrap_or(t.samples.len()));
    }
    tracks.retain(|t| !t.samples.is_empty());
    let frames = tracks.iter().find(|t| &t.kind == b"vide").map_or(0, |t| t.samples.len());
    if frames == 0 {
        return Err(broken("nothing is left of it"));
    }
    let chunks = chunks(&tracks);
    let size: u64 = tracks.iter().flat_map(|t| &t.samples).map(|s| s.size as u64).sum();
    let mut kind = Vec::new();
    put(&mut kind, b"ftyp", |out| out.extend_from_slice(b"mp42\0\0\0\0mp42isomavc1"));
    // The index says where things are, and so has to know how big it is itself.
    let wide = size > 3 << 30;
    let data = (kind.len() + index(&tracks, &chunks, 0, wide).len() + 16) as u64;
    let mut out = BufWriter::with_capacity(1 << 20, File::create(to)?);
    out.write_all(&kind)?;
    out.write_all(&index(&tracks, &chunks, data, wide))?;
    out.write_all(&1u32.to_be_bytes())?;
    out.write_all(b"mdat")?;
    out.write_all(&(size + 16).to_be_bytes())?;
    let mut buffer = Vec::new();
    for c in &chunks {
        let mut samples = tracks[c.track].samples[c.from..c.to].iter().peekable();
        while let Some(s) = samples.next() {
            // Those that lie together are read together.
            let mut long = s.size as u64;
            while let Some(n) = samples.next_if(|n| n.offset == s.offset + long) {
                long += n.size as u64;
            }
            buffer.resize(long as usize, 0);
            file.seek(SeekFrom::Start(s.offset))?;
            file.read_exact(&mut buffer)?;
            out.write_all(&buffer)?;
        }
    }
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(kind: &[u8; 4], scale: u32, samples: Vec<Sample>) -> Track {
        let mut format = vec![0, 0, 0, 0, 0, 0, 0, 1];
        put(&mut format, b"test", |out| out.extend_from_slice(b"how to decode it"));
        Track { id: 1, kind: *kind, scale, size: (320 << 16, 180 << 16), format, usual: (0, 0, 0), samples }
    }

    /// A recording in pieces, half a second each, as Windows writes them; every sample's bytes
    /// are its number.
    fn in_pieces(pieces: usize) -> Vec<u8> {
        let mut out = Vec::new();
        put(&mut out, b"ftyp", |o| o.extend_from_slice(b"mp42\0\0\0\0"));
        let empty = [track(b"vide", 600, vec![]), Track { id: 2, ..track(b"soun", 48_000, vec![]) }];
        out.extend_from_slice(&index(&empty, &[], 0, false));
        let mut n = 0u8;
        for _ in 0..pieces {
            let base = out.len() as u64;
            let mut data: Vec<u8> = Vec::new();
            let header = |start: u32, data: &mut Vec<u8>, n: &mut u8| {
                let mut out = Vec::new();
                data.clear();
                put(&mut out, b"moof", |out| {
                    for (id, count, duration) in [(1u32, 30u32, 10u32), (2, 20, 1200)] {
                        put(out, b"traf", |out| {
                            put(out, b"tfhd", |out| {
                                n32(out, &[1]);
                                n32(out, &[id]);
                                out.extend_from_slice(&base.to_be_bytes());
                            });
                            put(out, b"trun", |out| {
                                n32(out, &[0xF01, count, start + data.len() as u32]);
                                for i in 0..count {
                                    let size = 5 + i % 7;
                                    n32(out, &[duration, size, if i == 0 || id == 2 { 0 } else { 0x1_0000 }, 0]);
                                    data.extend(std::iter::repeat_n(*n, size as usize));
                                    *n = n.wrapping_add(1);
                                }
                            });
                        });
                    }
                });
                out
            };
            let mut again = n;
            let long = header(0, &mut data, &mut again).len() as u32;
            let moof = header(long + 8, &mut data, &mut n);
            out.extend_from_slice(&moof);
            put(&mut out, b"mdat", |o| o.extend_from_slice(&data));
        }
        out
    }

    /// A track's samples, with their bytes.
    type Whole = Vec<(Sample, Vec<u8>)>;

    /// Copies `data`, and gives each track's samples with their bytes.
    fn copied(data: &[u8], end: i64, name: &str) -> (usize, Vec<Whole>) {
        let folder = std::env::temp_dir().join(format!("screenmark-mp4-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (a, b) = (folder.join("a.mp4"), folder.join("b.mp4"));
        std::fs::write(&a, data).unwrap();
        let frames = copy(&a, &b, end).unwrap();
        let made = std::fs::read(&b).unwrap();
        let tracks = read(&mut File::open(&b).unwrap()).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let bytes = |s: &Sample| made[s.offset as usize..][..s.size as usize].to_vec();
        (frames, tracks.iter().map(|t| t.samples.iter().map(|s| (*s, bytes(s))).collect()).collect())
    }

    #[test]
    fn when_picture_and_sound_start() {
        let boxed = |name: &[u8; 4], inside: Vec<u8>| {
            let mut out = Vec::new();
            put(&mut out, name, |o| o.extend_from_slice(&inside));
            out
        };
        let numbers = |n: &[u32]| n.iter().flat_map(|n| n.to_be_bytes()).collect::<Vec<u8>>();
        let track = |kind: &[u8; 4], scale: u32, edits: &[u32], table: Vec<u8>| {
            let handler = [numbers(&[0, 0]), kind.to_vec()].concat();
            let media = [boxed(b"mdhd", numbers(&[0, 0, 0, scale])), boxed(b"hdlr", handler), boxed(b"minf", boxed(b"stbl", table))].concat();
            let list = [numbers(&[0, edits.len() as u32 / 3]), numbers(edits)].concat();
            boxed(b"trak", [boxed(b"edts", boxed(b"elst", list)), boxed(b"mdia", media)].concat())
        };
        // Frames come 1000 apart and wait for later ones: the first is shown at 2000.
        let table = [boxed(b"stts", numbers(&[0, 1, 4, 1000])), boxed(b"ctts", numbers(&[0, 2, 1, 2000, 3, 3000]))].concat();
        let moov = |picture: &[u32], sound: &[u32]| {
            [boxed(b"mvhd", numbers(&[0, 0, 0, 1000])), track(b"vide", 30_000, picture, table.clone()), track(b"soun", 48_000, sound, Vec::new())].concat()
        };
        let half = crate::clock::SECOND / 2;
        let late = starts_in(&moov(&[500, u32::MAX, 0, 4000, 2000, 0], &[4000, 0, 0])).unwrap();
        assert_eq!(late, Starts { picture: half, sound: 0, length: Some(half * 9) });
        // Half a second cut off the front of both.
        let cut = starts_in(&moov(&[4000, 17_000, 0], &[4000, 24_000, 0])).unwrap();
        assert_eq!(cut, Starts { picture: -half, sound: -half, length: Some(half * 8) });
        assert!(starts_in(&boxed(b"mvhd", numbers(&[0, 0, 0, 1000]))).is_err());
    }

    #[test]
    fn every_sample_of_every_piece_is_kept_in_order() {
        let (frames, tracks) = copied(&in_pieces(9), i64::MAX, "all");
        assert_eq!((frames, tracks[0].len(), tracks[1].len()), (270, 270, 180));
        for (t, count, before) in [(0, 30, 0), (1, 20, 30)] {
            for (i, (s, bytes)) in tracks[t].iter().enumerate() {
                let number = (i / count * 50 + before + i % count) as u8;
                assert!(bytes.iter().all(|b| *b == number), "track {t}, sample {i}");
                assert_eq!((s.size as usize, s.duration), (5 + i % count % 7, if t == 0 { 10 } else { 1200 }));
                assert_eq!(s.key, t == 1 || i % 30 == 0);
            }
        }
    }

    #[test]
    fn a_file_that_was_cut_off_keeps_what_arrived() {
        let whole = in_pieces(6);
        for cut in [whole.len() - 1, whole.len() - 200, whole.len() - 900, whole.len() * 2 / 3] {
            let (frames, tracks) = copied(&whole[..cut], i64::MAX, &format!("cut{cut}"));
            assert!((90..=180).contains(&frames), "{cut}: {frames}");
            assert!(tracks[0].iter().enumerate().all(|(i, (_, b))| b.iter().all(|b| *b == (i / 30 * 50 + i % 30) as u8)));
        }
    }

    #[test]
    fn the_end_can_be_left_off_also_of_an_ordinary_file() {
        let (frames, tracks) = copied(&in_pieces(6), 12_500_000, "end");
        assert_eq!((frames, tracks[1].len()), (75, 50));
    }
}
