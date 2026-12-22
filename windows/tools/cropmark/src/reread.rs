//! Reading saved table rows again: a collection's rows keep the text the OCR gave when they
//! were split, so a better reading only reaches them this way. The saved text is corrected
//! word by word rather than replaced: it knows the table's columns, leaves out a header
//! repeated on every picture, and has nothing from what was drawn on the picture since.

use crate::capture::ocr::digits_in_numbers;
use crate::split::{Word, row_text};
use image::RgbaImage;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A collection to read again: each row's clip id, picture (PNG) and saved text.
#[derive(Debug)]
pub struct Job {
    pub collection: i64,
    pub name: String,
    pub rows: Vec<(i64, Vec<u8>, String)>,
}

/// The rows whose text changed: clip id, the text it was corrected from, the corrected text.
#[derive(Debug)]
pub struct Reread {
    pub collection: i64,
    pub name: String,
    pub changed: Vec<(i64, String, String)>,
}

/// Reads every row with `read` (the OCR), on a few threads. Blocking; call it from a worker thread.
pub fn run(job: Job, read: impl Fn(&RgbaImage) -> Vec<Word> + Sync) -> Reread {
    // Each reading runs two engines of its own: leave the PC room for other work.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() / 3).clamp(1, 4);
    let next = AtomicUsize::new(0);
    let work = || {
        let mut changed = Vec::new();
        while let Some((id, png, old)) = job.rows.get(next.fetch_add(1, Ordering::Relaxed)) {
            let Ok(picture) = image::load_from_memory(png) else { continue };
            let picture = picture.to_rgba8();
            let gap = (picture.width() as f32 * 0.02).max(16.0);
            let new = corrected(old, &read(&picture), gap);
            if new != *old {
                changed.push((*id, old.clone(), new));
            }
        }
        changed
    };
    let changed = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
    });
    Reread { collection: job.collection, name: job.name, changed }
}

/// `old`, a row's saved text, with its misread words replaced by the ones in `words` (the same
/// row, read again) that are most like them. A row saved without text gets all of `words`.
pub fn corrected(old: &str, words: &[Word], gap: f32) -> String {
    if old.trim().is_empty() {
        return row_text(words, &[], gap);
    }
    let mut cells: Vec<Vec<String>> = old.split('\t').map(|cell| cell.split(' ').map(digits_in_numbers).collect()).collect();
    let mut new: Vec<(f32, &str)> = words.iter().map(|w| (w.left, w.text.trim())).filter(|w| !w.1.is_empty()).collect();
    new.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut left: Vec<Option<&str>> = new.into_iter().map(|w| Some(w.1)).collect();

    // Words read the same both times are right; what's left over are the differences.
    let mut open: Vec<(usize, usize)> = Vec::new();
    for (c, cell) in cells.iter().enumerate() {
        for (w, word) in cell.iter().enumerate() {
            match left.iter_mut().find(|n| **n == Some(word.as_str())) {
                Some(n) => *n = None,
                None if word.is_empty() || is_whole_hex(word) => {}
                None => open.push((c, w)),
            }
        }
    }
    // The most alike first; between equals, the ones nearest in the row's order.
    let mut pairs: Vec<(f32, usize, usize, usize)> = Vec::new();
    for (o, &(c, w)) in open.iter().enumerate() {
        for (n, word) in left.iter().enumerate() {
            let Some(word) = word else { continue };
            let score = likeness(&cells[c][w], word);
            if score >= 0.6 {
                pairs.push((score, o.abs_diff(n), o, n));
            }
        }
    }
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut done = vec![false; open.len()];
    let mut joined: Vec<String> = Vec::new();
    for (_, _, o, n) in pairs {
        if done[o] {
            continue;
        }
        let Some(word) = left[n].take() else { continue };
        done[o] = true;
        let (c, w) = open[o];
        if is_whole_hex(word) && !cells[c][w].contains(tail(word)) {
            joined.push(tail(word).to_string());
        }
        cells[c][w] = word.to_string();
    }
    // A hash that had been split at its dots is whole again: its loose end goes.
    for (o, &(c, w)) in open.iter().enumerate() {
        let end = cells[c][w].trim_start_matches(is_dot).to_string();
        if !done[o]
            && let Some(j) = joined.iter().position(|t| same_letters(t, &end) >= 0.6)
        {
            joined.remove(j);
            cells[c][w].clear();
        }
    }
    cells.iter().map(|cell| cell.iter().filter(|w| !w.is_empty()).map(String::as_str).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\t")
}

fn is_dot(c: char) -> bool {
    c == '.' || c == '…'
}

/// The part of a shortened hash after its dots.
fn tail(word: &str) -> &str {
    word.rsplit(is_dot).next().unwrap_or(word)
}

/// A hash or address read whole, shortened ("0x7b30...cd62e8") or not: never replaced.
fn is_whole_hex(word: &str) -> bool {
    let Some(rest) = word.strip_prefix("0x") else { return false };
    let hex = |s: &str| s.len() >= 4 && s.chars().all(|c| c.is_ascii_hexdigit());
    match rest.split_once(is_dot) {
        Some((head, end)) => hex(head) && hex(end.trim_start_matches(is_dot)),
        None => hex(rest) && rest.len() >= 40,
    }
}

/// How alike a saved word and one read again are, 0 to 1.
fn likeness(old: &str, new: &str) -> f32 {
    // Only a whole hash is better than a misread one.
    if (old.starts_with("0x") || old.starts_with("Ox") || old.starts_with("ox")) && !is_whole_hex(new) {
        return 0.0;
    }
    // The start of a hash that was split at its dots: compare the starts.
    let start = old.trim_end_matches(is_dot);
    if start.len() >= 6 && start.len() < old.len() && is_whole_hex(new) {
        return same_letters(start, new.split(is_dot).next().unwrap_or(new));
    }
    // A number stays a number.
    let number = |s: &str| s.chars().any(|c| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || ".,:/-+%".contains(c));
    if number(old) && !number(new) {
        return 0.0;
    }
    same_letters(old, new)
}

/// 1 minus the share of letters to change to turn one word into the other (edit distance).
fn same_letters(old: &str, new: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    // One row of the table at a time.
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = (diagonal + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            diagonal = std::mem::replace(&mut row[j + 1], cost);
        }
    }
    1.0 - row[b.len()] as f32 / a.len().max(b.len()).max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words 100 px apart, in this order.
    fn words(texts: &[&str]) -> Vec<Word> {
        texts.iter().enumerate().map(|(i, t)| Word { left: i as f32 * 100.0, right: i as f32 * 100.0 + 50.0, text: (*t).into() }).collect()
    }

    fn fix(old: &str, new: &[&str]) -> String {
        corrected(old, &words(new), 20.0)
    }

    #[test]
    fn misread_words_are_corrected_in_their_columns() {
        assert_eq!(fix("OxabÆ20...344de7 • Finalized\t2026/12/20\t75", &["0xabf120...344de7", "e", "Finalized", "2026/12/20", "75"]), "0xabf120...344de7 • Finalized\t2026/12/20\t75");
        // Two words of a cell read in the other order stay where they were.
        assert_eq!(fix("To From Oxsgab1c...27046b\tAcrne", &["From", "0x59ab1c...27046b", "To", "Acme"]), "To From 0x59ab1c...27046b\tAcme");
    }

    #[test]
    fn a_split_hash_becomes_whole_and_its_loose_end_goes() {
        assert_eq!(fix("Oxlbbc3d. • Finalized ..c8e14f\t150", &["0x1bbc3d...c8e14f", "Finalized", "150"]), "0x1bbc3d...c8e14f • Finalized\t150");
        assert_eq!(fix("0x33b2da. • Finalized\t2026/12/17", &["0x33b2da...dc7e95", "Finalized", "2026/12/17"]), "0x33b2da...dc7e95 • Finalized\t2026/12/17");
    }

    #[test]
    fn what_was_right_stays() {
        // A whole hash, whatever the new reading says; a number never becomes a word.
        assert_eq!(fix("0x41d582...7a6b22\t1200", &["Oxæd582...7a6b22", "I2OO"]), "0x41d582...7a6b22\t1200");
        // A misread hash is only replaced by a whole one, and what can only be digits is corrected.
        assert_eq!(fix("OxabÆ20...344de7 Ox0473e8...CDCIOba5", &["OxabÄ20...344de7", "Ox0473ä...CDCIOba5"]), "OxabÆ20...344de7 0x0473e8...CDC10ba5");
        // Nothing is lost, and nothing is added: a repeated header, or a note drawn on the picture.
        assert_eq!(fix("INV-1041\tAcme Ltd", &["Number", "Customer", "INV-1041", "Acme", "PAID"]), "INV-1041\tAcme Ltd");
        assert_eq!(fix("INV-1041\t\tAcme", &[]), "INV-1041\t\tAcme");
    }

    #[test]
    fn a_row_without_text_gets_what_is_read() {
        assert_eq!(fix("", &["INV-1041", "Acme"]), "INV-1041\tAcme");
    }

    #[test]
    fn only_changed_rows_come_back() {
        let mut png = std::io::Cursor::new(Vec::new());
        RgbaImage::new(60, 20).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let rows = vec![(1, png.clone(), "Acrne".into()), (2, png.clone(), "Acme".into()), (3, vec![0], "Acrne".into()), (4, png, String::new())];
        let mut done = run(Job { collection: 7, name: "Orders".into(), rows }, |_| words(&["Acme"]));
        done.changed.sort();
        assert_eq!(done.changed, [(1, "Acrne".into(), "Acme".into()), (4, String::new(), "Acme".into())]);
        assert_eq!((done.collection, done.name.as_str()), (7, "Orders"));
    }
}
