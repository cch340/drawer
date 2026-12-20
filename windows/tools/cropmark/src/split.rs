//! Split into rows: cutting a screenshot of a table (Excel, a web page) into one image per
//! row, for Clipmark to keep as a collection.
//!
//! Where the cuts go, in order of trust:
//! 1. Gridlines: thin lines across most of the width (Excel, bordered web tables).
//! 2. Banding: the background color changing from row to row (striped tables).
//! 3. Gaps: blank strips between lines of text (tables with neither).
//!
//! The cuts are only a first guess: the editor shows them and lets the person move, add and
//! remove them. Each row's text (read by OCR) becomes the clip's searchable text; its columns
//! are split by the table's vertical gridlines when it has them, else by wide gaps between
//! words, and joined with tabs so the text pastes into spreadsheet cells.

use image::RgbaImage;

/// A gridline must cross at least this share of the width.
const LINE_SPAN: f32 = 0.6;
/// The smallest row kept, in pixels; thinner slices are merged into their neighbor.
pub const MIN_ROW: u32 = 8;
/// Two pixels differ when their luminance does by at least this much (0–255).
const LINE_CONTRAST: i32 = 12;

fn luma(p: &image::Rgba<u8>) -> i32 {
    (p[0] as i32 * 299 + p[1] as i32 * 587 + p[2] as i32 * 114) / 1000
}

/// The luminance of every pixel, row by row.
fn luma_rows(img: &RgbaImage) -> Vec<Vec<i32>> {
    img.rows().map(|row| row.map(luma).collect()).collect()
}

/// The y of each horizontal gridline (the middle of its thickness).
pub fn horizontal_lines(img: &RgbaImage) -> Vec<u32> {
    let l = luma_rows(img);
    lines_in(&l, img.width() as usize, img.height() as usize)
}

/// The x of each vertical gridline.
pub fn vertical_lines(img: &RgbaImage) -> Vec<u32> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let rows = luma_rows(img);
    // Transposed: columns become rows.
    let cols: Vec<Vec<i32>> = (0..w).map(|x| (0..h).map(|y| rows[y][x]).collect()).collect();
    lines_in(&cols, h, w)
}

/// Lines across `lines` (each `len` long): a run of 1–3 lines whose pixels stand out from
/// both 2–3 lines before and after, across `LINE_SPAN` of their length.
fn lines_in(l: &[Vec<i32>], len: usize, count: usize) -> Vec<u32> {
    let is_line = |y: usize| -> bool {
        if y < 2 || y + 2 >= count {
            return false;
        }
        let (up, down) = (if y >= 3 { y - 3 } else { y - 2 }, (y + 3).min(count - 1));
        let hits = (0..len)
            .filter(|&x| {
                let v = l[y][x];
                let above = v - l[y - 2][x];
                let below = v - l[(y + 2).min(count - 1)][x];
                let far_above = v - l[up][x];
                let far_below = v - l[down][x];
                let stands_out = |d1: i32, d2: i32| d1.abs() >= LINE_CONTRAST && d2.abs() >= LINE_CONTRAST && d1.signum() == d2.signum();
                stands_out(above, below) || stands_out(far_above, far_below)
            })
            .count();
        hits as f32 >= LINE_SPAN * len as f32
    };
    let mut out = Vec::new();
    let mut y = 0;
    while y < count {
        if is_line(y) {
            let start = y;
            while y < count && is_line(y) {
                y += 1;
            }
            // A thick band is a filled row, not a line.
            if y - start <= 3 {
                out.push(((start + y - 1) / 2) as u32);
            }
        } else {
            y += 1;
        }
    }
    out
}

/// The background luminance of each row: its most common value (text doesn't move it).
fn row_backgrounds(img: &RgbaImage) -> Vec<i32> {
    img.rows()
        .map(|row| {
            let mut hist = [0u32; 64];
            for p in row {
                hist[(luma(p) / 4) as usize] += 1;
            }
            hist.iter().enumerate().max_by_key(|(_, n)| **n).map_or(0, |(i, _)| i as i32 * 4 + 2)
        })
        .collect()
}

/// Where the background changes and stays changed for at least `MIN_ROW` rows (striped rows).
fn band_edges(img: &RgbaImage) -> Vec<u32> {
    let bg = row_backgrounds(img);
    let mut edges = Vec::new();
    let mut current = bg.first().copied().unwrap_or(0);
    let mut y = 1;
    while y < bg.len() {
        if (bg[y] - current).abs() >= 6 {
            let stays = bg[y..(y + MIN_ROW as usize).min(bg.len())].iter().all(|v| (v - bg[y]).abs() < 6);
            if stays {
                edges.push(y as u32);
                current = bg[y];
                y += MIN_ROW as usize;
                continue;
            }
        }
        y += 1;
    }
    edges
}

/// The middle of each blank strip between bands of text.
fn text_gaps(img: &RgbaImage) -> Vec<u32> {
    let bg = row_backgrounds(img);
    let w = img.width().max(1) as f32;
    let inked: Vec<bool> = img
        .rows()
        .zip(&bg)
        .map(|(row, b)| row.filter(|p| (luma(p) - b).abs() > 40).count() as f32 / w > 0.002)
        .collect();
    let mut cuts = Vec::new();
    let mut y = 0;
    let mut seen_text = false;
    while y < inked.len() {
        if inked[y] {
            seen_text = true;
            y += 1;
            continue;
        }
        let start = y;
        while y < inked.len() && !inked[y] {
            y += 1;
        }
        // A gap between two bands of text (not the margin at the top or bottom).
        if seen_text && y < inked.len() && y - start >= 3 {
            cuts.push(((start + y) / 2) as u32);
        }
    }
    cuts
}

/// Drops cuts too close to the edges or to each other, keeping rows at least `MIN_ROW` tall.
pub fn tidy(mut cuts: Vec<u32>, height: u32) -> Vec<u32> {
    cuts.sort_unstable();
    cuts.dedup();
    let mut out: Vec<u32> = Vec::new();
    for c in cuts {
        if c < MIN_ROW || c + MIN_ROW > height {
            continue;
        }
        if out.last().is_some_and(|last| c - last < MIN_ROW) {
            continue;
        }
        out.push(c);
    }
    out
}

/// Where to cut `img` into rows (y positions, top to bottom, not including 0 or the height).
pub fn find_cuts(img: &RgbaImage) -> Vec<u32> {
    let h = img.height();
    let lines = tidy(horizontal_lines(img), h);
    if lines.len() >= 2 {
        return lines;
    }
    let bands = tidy(band_edges(img), h);
    if bands.len() >= 2 {
        return bands;
    }
    tidy(text_gaps(img), h)
}

/// The rows between `cuts`: (top, bottom) pairs covering the whole height.
pub fn rows(cuts: &[u32], height: u32) -> Vec<(u32, u32)> {
    let mut edges = vec![0];
    edges.extend(cuts.iter().copied().filter(|c| *c > 0 && *c < height));
    edges.push(height);
    edges.windows(2).filter(|w| w[1] > w[0]).map(|w| (w[0], w[1])).collect()
}

/// One row's image: the strip from `top` to `bottom`, with `header` (another strip) above it
/// when the header is repeated.
pub fn row_image(img: &RgbaImage, (top, bottom): (u32, u32), header: Option<(u32, u32)>) -> RgbaImage {
    let w = img.width();
    let strip = |(t, b): (u32, u32)| image::imageops::crop_imm(img, 0, t, w, b - t).to_image();
    let row = strip((top, bottom));
    let Some(header) = header else { return row };
    let head = strip(header);
    let mut out = RgbaImage::new(w, head.height() + row.height());
    image::imageops::replace(&mut out, &head, 0, 0);
    image::imageops::replace(&mut out, &row, 0, head.height() as i64);
    out
}

/// Rows ready for Clipmark: a name for the collection, and each row's picture and text.
#[derive(Clone, Debug)]
pub struct RowBatch {
    pub name: String,
    pub rows: Vec<(RgbaImage, String)>,
    /// Add to the end of this existing collection instead of making a new one.
    pub into: Option<i64>,
    /// Keep the rows as a collection; `false` puts them in the history as ordinary clips.
    pub collection: bool,
}

/// A collection Clipmark already has, offered in the split bar to add rows to.
#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub rows: usize,
}

static COLLECTIONS: std::sync::Mutex<Vec<Collection>> = std::sync::Mutex::new(Vec::new());

/// Drawer keeps this up to date with Clipmark's collections (newest first); empty when
/// Clipmark is off.
pub fn set_collections(list: Vec<Collection>) {
    if let Ok(mut c) = COLLECTIONS.lock() {
        *c = list;
    }
}

pub fn collections() -> Vec<Collection> {
    COLLECTIONS.lock().map(|c| c.clone()).unwrap_or_default()
}

/// A word the OCR found, with where it is in the row (pixels).
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub left: f32,
    pub right: f32,
    pub text: String,
}

/// A row's words as tab-separated columns. With `columns` (the x of each vertical gridline)
/// words fall into the column they're in; without, a gap wider than `gap` starts a new column.
pub fn row_text(words: &[Word], columns: &[u32], gap: f32) -> String {
    let mut words: Vec<&Word> = words.iter().filter(|w| !w.text.trim().is_empty()).collect();
    words.sort_by(|a, b| a.left.total_cmp(&b.left));
    if words.is_empty() {
        return String::new();
    }
    let mut cells: Vec<Vec<&str>> = Vec::new();
    if !columns.is_empty() {
        // A word's column: how many lines are left of its middle.
        let column_of = |w: &Word| columns.iter().filter(|c| (**c as f32) < (w.left + w.right) / 2.0).count();
        let last = words.iter().map(|w| column_of(w)).max().unwrap_or(0);
        cells.resize(last + 1, Vec::new());
        for w in &words {
            cells[column_of(w)].push(&w.text);
        }
        // A line left of every word is the table's outer border: nothing is left of it.
        if (columns[0] as f32) < words[0].left {
            cells.remove(0);
        }    } else {
        let mut right = f32::MIN;
        for w in &words {
            if cells.is_empty() || w.left - right > gap {
                cells.push(Vec::new());
            }
            cells.last_mut().expect("just pushed").push(&w.text);
            right = right.max(w.right);
        }
    }
    cells.iter().map(|c| c.join(" ")).collect::<Vec<_>>().join("\t").trim_end_matches('\t').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);
    const GRID: Rgba<u8> = Rgba([200, 200, 200, 255]);
    const INK: Rgba<u8> = Rgba([20, 20, 20, 255]);

    /// "Text": short dark marks along a row's middle, like a line of words.
    fn words(img: &mut RgbaImage, top: u32, bottom: u32) {
        let y = (top + bottom) / 2;
        // About a quarter of the width inked, in word-like runs: like real text.
        for x in (12..img.width().saturating_sub(12)).filter(|x| x % 24 < 6 || (x % 24 > 8 && x % 24 < 11)) {
            for dy in 0..4 {
                img.put_pixel(x, y - 2 + dy, INK);
            }
        }
    }

    /// A white table of `n` rows `h` tall with 1 px gridlines between them (and, if `cols`,
    /// vertical lines too).
    fn grid_table(n: u32, h: u32, cols: &[u32]) -> RgbaImage {
        let mut img = RgbaImage::from_pixel(400, n * h + 1, WHITE);
        for r in 0..=n {
            for x in 0..400 {
                img.put_pixel(x, r * h, GRID);
            }
        }
        for &c in cols {
            for y in 0..img.height() {
                img.put_pixel(c, y, GRID);
            }
        }
        for r in 0..n {
            words(&mut img, r * h, (r + 1) * h);
        }
        img
    }

    #[test]
    fn gridlines_make_the_cuts() {
        let img = grid_table(5, 30, &[]);
        let cuts = find_cuts(&img);
        assert_eq!(cuts, vec![30, 60, 90, 120], "the outer lines are edges, not cuts");
        assert_eq!(rows(&cuts, img.height()).len(), 5);
    }

    #[test]
    fn vertical_gridlines_are_found_too() {
        let img = grid_table(3, 30, &[100, 250]);
        assert_eq!(vertical_lines(&img), vec![100, 250]);
    }

    #[test]
    fn striped_rows_without_lines_cut_at_the_color_change() {
        let mut img = RgbaImage::from_pixel(300, 120, WHITE);
        for y in (30..60).chain(90..120) {
            for x in 0..300 {
                img.put_pixel(x, y, Rgba([235, 240, 248, 255]));
            }
        }
        for r in 0..4 {
            words(&mut img, r * 30, (r + 1) * 30);
        }
        assert_eq!(find_cuts(&img), vec![30, 60, 90]);
    }

    #[test]
    fn plain_text_rows_cut_in_the_gaps() {
        let mut img = RgbaImage::from_pixel(300, 100, WHITE);
        for r in 0..4 {
            words(&mut img, r * 25, (r + 1) * 25);
        }
        let cuts = find_cuts(&img);
        assert_eq!(cuts.len(), 3, "{cuts:?}");
        for (c, expected) in cuts.iter().zip([25, 50, 75]) {
            assert!((*c as i32 - expected).abs() <= 2, "{cuts:?}");
        }
    }

    #[test]
    fn a_thick_band_is_not_a_line() {
        let mut img = RgbaImage::from_pixel(200, 80, WHITE);
        for y in 30..50 {
            for x in 0..200 {
                img.put_pixel(x, y, INK);
            }
        }
        assert!(horizontal_lines(&img).is_empty());
    }

    #[test]
    fn faint_web_dividers_count_but_text_does_not() {
        // #EAEAEA rows on a #FBFBFB card, as on many web pages and in Windows' own Settings.
        let mut img = RgbaImage::from_pixel(300, 120, Rgba([251, 251, 251, 255]));
        for r in 1..4 {
            for x in 0..300 {
                img.put_pixel(x, r * 30, Rgba([234, 234, 234, 255]));
            }
        }
        for r in 0..4 {
            words(&mut img, r * 30, (r + 1) * 30);
        }
        assert_eq!(find_cuts(&img), vec![30, 60, 90]);
    }

    #[test]
    fn tidy_drops_edges_and_slivers() {
        assert_eq!(tidy(vec![2, 40, 43, 80, 99], 100), vec![40, 80]);
        assert_eq!(rows(&[40, 80], 100), vec![(0, 40), (40, 80), (80, 100)]);
    }

    #[test]
    fn a_repeated_header_goes_on_top() {
        let img = grid_table(3, 30, &[]);
        let row = row_image(&img, (60, 90), Some((0, 30)));
        assert_eq!(row.dimensions(), (400, 60));
        assert_eq!(*row.get_pixel(5, 0), GRID, "the header's top line");
        assert_eq!(row_image(&img, (60, 90), None).dimensions(), (400, 30));
    }

    fn w(left: f32, right: f32, text: &str) -> Word {
        Word { left, right, text: text.into() }
    }

    #[test]
    fn columns_from_gridlines_become_tabs() {
        let words = [w(10.0, 60.0, "18"), w(65.0, 90.0, "Dec"), w(110.0, 160.0, "Acme"), w(260.0, 300.0, "1,200")];
        assert_eq!(row_text(&words, &[100, 250], 12.0), "18 Dec\tAcme\t1,200");
        // An empty middle cell keeps its tab.
        let words = [w(10.0, 60.0, "A"), w(260.0, 300.0, "C")];
        assert_eq!(row_text(&words, &[100, 250], 12.0), "A\t\tC");
    }

    #[test]
    fn without_gridlines_wide_gaps_split_columns() {
        let words = [w(10.0, 40.0, "Acme"), w(45.0, 80.0, "Ltd"), w(160.0, 200.0, "1,200")];
        assert_eq!(row_text(&words, &[], 30.0), "Acme Ltd\t1,200");
        assert_eq!(row_text(&[], &[], 30.0), "");
    }
}
