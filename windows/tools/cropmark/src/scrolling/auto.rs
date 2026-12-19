//! Full Page Capture: Cropmark scrolls the page itself instead of waiting for the user to.
//! It goes to the top first, then scrolls down a step at a time, waits for the page to
//! settle after each step (browsers animate the scroll), and stitches what came into view.
//! It stops when scrolling no longer moves anything (the bottom), at the height limit, or
//! when the user presses Done or Cancel.
//!
//! The loop talks to the page through `Page`, so tests can run it on a simulated page.

use super::stitcher::{Outcome, Stitcher};
use image::RgbaImage;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// What the loop needs from the page under the capture area.
pub trait Page {
    /// The area as it looks now.
    fn frame(&mut self) -> Result<RgbaImage, String>;
    /// Turns the mouse wheel by `notches`: positive scrolls down, negative up.
    fn scroll(&mut self, notches: i32);
}

/// How long to wait between looks while the page settles.
pub const POLL: Duration = Duration::from_millis(60);
/// Looks in a row without movement that count as settled.
const STILL_LOOKS: u32 = 3;
/// Give up waiting for a step to settle after this many looks (an animation that never ends).
const MAX_LOOKS: u32 = 30;
/// Steps up while going to the top, at most (a very long page, or one that never stops).
const MAX_UP_STEPS: u32 = 60;
/// Notches per step while going to the top.
const UP_NOTCHES: i32 = 15;
/// Notches per step down are kept between these.
const MIN_NOTCHES: i32 = 1;
const MAX_NOTCHES: i32 = 12;
/// Steps in a row that move nothing before the page counts as finished. The second try waits
/// longer, for pages that load more rows when you reach the bottom.
const STUCK_STEPS: u32 = 2;
const LAZY_WAIT: Duration = Duration::from_millis(700);

/// What the loop tells the app as it goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    /// Going to the top of the page.
    Rewinding,
    /// A stitching step: as in a manual scrolling capture.
    Step { outcome: Outcome, height: u32, problem: Option<String> },
    /// The bottom (or the height limit) was reached.
    Finished,
}

/// Runs a full-page capture until the page ends or `stop` is set.
pub fn run<P: Page>(page: &mut P, stop: &AtomicBool, mut report: impl FnMut(Progress), wait: impl Fn(Duration)) -> Stitcher {
    let mut stitcher = Stitcher::new();
    let stopped = || stop.load(Ordering::SeqCst);

    // Go to the top: scroll up until it stops moving.
    report(Progress::Rewinding);
    let mut last = match page.frame() {
        Ok(frame) => frame,
        Err(e) => {
            report(Progress::Step { outcome: Outcome::Unchanged, height: 0, problem: Some(format!("Capture failed: {e}")) });
            return stitcher;
        }
    };
    for _ in 0..MAX_UP_STEPS {
        if stopped() {
            return stitcher;
        }
        page.scroll(-UP_NOTCHES);
        let (frame, _) = settle(page, &last, &wait);
        let moved = !same(&frame, &last);
        last = frame;
        if !moved {
            break;
        }
    }

    // Start from the top frame.
    let started = stitcher.add(&last);
    report(Progress::Step { outcome: started, height: stitcher.height(), problem: None });
    let frame_h = last.height().max(1);
    let mut notches = MIN_NOTCHES;
    let mut stuck = 0;
    while !stopped() {
        page.scroll(notches);
        let before = stitcher.height();
        let mut lost = false;
        let mut full = false;
        // Stitch every look while the page moves: each one overlaps the last kept frame.
        let mut still = 0;
        for _ in 0..MAX_LOOKS {
            wait(POLL);
            if stopped() {
                return stitcher;
            }
            let frame = match page.frame() {
                Ok(frame) => frame,
                Err(e) => {
                    report(Progress::Step { outcome: Outcome::Unchanged, height: stitcher.height(), problem: Some(format!("Capture failed: {e}")) });
                    continue;
                }
            };
            let outcome = stitcher.add(&frame);
            match outcome {
                Outcome::Added(_) => {
                    still = 0;
                    report(Progress::Step { outcome, height: stitcher.height(), problem: None });
                }
                Outcome::LostTrack => {
                    lost = true;
                    break;
                }
                Outcome::Full => {
                    full = true;
                    break;
                }
                Outcome::Unchanged | Outcome::Started => {
                    still += 1;
                    if still >= STILL_LOOKS && same(&frame, &last) {
                        break;
                    }
                }
            }
            last = frame;
        }
        if full {
            report(Progress::Step { outcome: Outcome::Full, height: stitcher.height(), problem: None });
            break;
        }
        if lost {
            // That step went past the last kept frame: go back and take smaller steps.
            report(Progress::Step { outcome: Outcome::LostTrack, height: stitcher.height(), problem: None });
            page.scroll(-notches);
            let (frame, _) = settle(page, &last, &wait);
            last = frame;
            if notches == MIN_NOTCHES {
                // Even one notch jumps too far (a huge wheel setting): give what we have.
                break;
            }
            notches = (notches / 2).max(MIN_NOTCHES);
            continue;
        }
        let moved = stitcher.height() - before;
        if moved == 0 {
            stuck += 1;
            if stuck >= STUCK_STEPS {
                break;
            }
            wait(LAZY_WAIT);
            continue;
        }
        stuck = 0;
        notches = next_notches(notches, moved, frame_h);
    }
    report(Progress::Finished);
    stitcher
}

/// Notches for the next step, so a step moves about half the area: far enough to be quick,
/// short enough that the frames always overlap.
pub fn next_notches(notches: i32, moved: u32, frame_h: u32) -> i32 {
    let per_notch = (moved as f32 / notches.max(1) as f32).max(1.0);
    let want = (frame_h as f32 * 0.5 / per_notch).floor() as i32;
    want.clamp(MIN_NOTCHES, MAX_NOTCHES)
}

/// Waits until the page stops moving; the last frame, and whether it moved from `from`.
fn settle<P: Page>(page: &mut P, from: &RgbaImage, wait: &impl Fn(Duration)) -> (RgbaImage, bool) {
    let mut last = from.clone();
    let mut still = 0;
    for _ in 0..MAX_LOOKS {
        wait(POLL);
        let Ok(frame) = page.frame() else { continue };
        if same(&frame, &last) {
            still += 1;
            if still >= STILL_LOOKS {
                break;
            }
        } else {
            still = 0;
            last = frame;
        }
    }
    let moved = !same(&last, from);
    (last, moved)
}

/// Whether two looks show the same thing, ignoring a blinking cursor or a tiny animation.
pub fn same(a: &RgbaImage, b: &RgbaImage) -> bool {
    if a.dimensions() != b.dimensions() {
        return false;
    }
    let (fa, fb) = (super::stitcher::row_fingerprints(a), super::stitcher::row_fingerprints(b));
    let total: u64 = fa.iter().zip(&fb).map(|(x, y)| x.abs_diff(*y) as u64).sum();
    (total as f64 / fa.len().max(1) as f64) < 0.5
}

/// The real page: the screen inside `area`, scrolled by wheel turns at its centre.
pub struct ScreenPage {
    area: crate::PixelRect,
    /// Where the pointer was, to put it back afterwards.
    pointer: (i32, i32),
}

impl ScreenPage {
    pub fn new(area: crate::PixelRect) -> ScreenPage {
        ScreenPage { area, pointer: drawer_win::input::cursor_position() }
    }
}

impl Drop for ScreenPage {
    fn drop(&mut self) {
        drawer_win::input::move_cursor(self.pointer.0, self.pointer.1);
    }
}

impl Page for ScreenPage {
    fn frame(&mut self) -> Result<RgbaImage, String> {
        crate::capture::screen::capture_rect(self.area)
    }

    fn scroll(&mut self, notches: i32) {
        let (x, y) = (self.area.x + self.area.w as i32 / 2, self.area.y + self.area.h as i32 / 2);
        drawer_win::input::send_wheel(x, y, notches);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scrolling::stitcher::sample_page;
    use std::cell::Cell;

    /// A page `total` rows tall seen through a `view`-row window, scrolled `per_notch` rows a
    /// notch. Like a browser, a scroll takes a few looks to finish (it moves a third each look).
    struct FakePage {
        page: RgbaImage,
        view: u32,
        per_notch: i32,
        top: f32,
        target: i32,
        looks: Cell<u32>,
        /// Rows added when the bottom is first reached (a page that loads more).
        lazy: Option<u32>,
        /// Jumps straight to the new place, with no animation.
        instant: bool,
    }

    impl FakePage {
        fn new(total: u32, view: u32, per_notch: i32) -> FakePage {
            FakePage { page: sample_page(320, total), view, per_notch, top: 0.0, target: 0, looks: Cell::new(0), lazy: None, instant: false }
        }
        fn max_top(&self) -> i32 {
            (self.page.height() - self.view) as i32
        }
    }

    impl Page for FakePage {
        fn frame(&mut self) -> Result<RgbaImage, String> {
            self.looks.set(self.looks.get() + 1);
            // Animate a third of the way, snapping when close.
            let gap = self.target as f32 - self.top;
            self.top = if self.instant || gap.abs() < 3.0 { self.target as f32 } else { self.top + gap / 3.0 };
            let top = self.top.round() as u32;
            Ok(image::imageops::crop_imm(&self.page, 0, top, self.page.width(), self.view).to_image())
        }
        fn scroll(&mut self, notches: i32) {
            self.target = (self.target + notches * self.per_notch).clamp(0, self.max_top());
            if self.target == self.max_top()
                && let Some(more) = self.lazy.take()
            {
                // The page grows by `more` rows of new content.
                self.page = sample_page(self.page.width(), self.page.height() + more);
            }
        }
    }

    fn capture(page: &mut FakePage) -> (RgbaImage, Vec<Progress>) {
        let stop = AtomicBool::new(false);
        let mut seen = Vec::new();
        let s = run(page, &stop, |p| seen.push(p), |_| {});
        (s.compose().unwrap(), seen)
    }

    #[test]
    fn captures_the_whole_page_from_the_top() {
        let mut page = FakePage::new(4000, 600, 100);
        page.top = 1500.0; // the user was half way down
        page.target = 1500;
        let (image, seen) = capture(&mut page);
        assert_eq!(seen.first(), Some(&Progress::Rewinding));
        assert_eq!(seen.last(), Some(&Progress::Finished));
        assert_eq!(image.height(), 4000);
        assert!(image == page.page, "the stitched page differs from the real one");
    }

    #[test]
    fn a_wheel_that_jumps_too_far_is_turned_down() {
        // 500 rows a notch on a 600-row view: one notch is fine, two would lose track.
        let mut page = FakePage::new(3000, 600, 500);
        let (image, _) = capture(&mut page);
        assert!(image == page.page);
    }

    #[test]
    fn a_wheel_that_always_jumps_too_far_gives_what_it_has() {
        let mut page = FakePage::new(3000, 600, 550);
        page.instant = true;
        let (image, seen) = capture(&mut page);
        assert_eq!(image.height(), 600, "only the first screen can be joined");
        assert!(seen.iter().any(|p| matches!(p, Progress::Step { outcome: Outcome::LostTrack, .. })));
        assert_eq!(seen.last(), Some(&Progress::Finished));
    }

    #[test]
    fn instant_jumps_that_fit_are_joined() {
        let mut page = FakePage::new(3000, 600, 90);
        page.instant = true;
        let (image, _) = capture(&mut page);
        assert!(image == page.page);
    }

    #[test]
    fn small_notches_speed_up() {
        assert_eq!(next_notches(1, 40, 800), 10);
        assert_eq!(next_notches(10, 400, 800), 10);
        assert_eq!(next_notches(4, 2000, 800), 1);
        assert_eq!(next_notches(1, 4, 2000), MAX_NOTCHES);
    }

    #[test]
    fn rows_loaded_at_the_bottom_are_captured_too() {
        let mut page = FakePage::new(2000, 500, 120);
        page.lazy = Some(900);
        let (image, _) = capture(&mut page);
        assert_eq!(image.height(), 2900);
        assert!(image == page.page);
    }

    #[test]
    fn a_page_that_fits_is_one_frame() {
        let mut page = FakePage::new(400, 400, 100);
        let (image, seen) = capture(&mut page);
        assert_eq!(image.height(), 400);
        assert_eq!(seen.last(), Some(&Progress::Finished));
    }

    #[test]
    fn stopping_ends_it_early() {
        let mut page = FakePage::new(4000, 600, 100);
        let stop = AtomicBool::new(false);
        let mut steps = 0;
        let s = run(
            &mut page,
            &stop,
            |p| {
                if matches!(p, Progress::Step { outcome: Outcome::Added(_), .. }) {
                    steps += 1;
                    if steps == 3 {
                        stop.store(true, Ordering::SeqCst);
                    }
                }
            },
            |_| {},
        );
        assert!(s.height() < 4000);
    }
}
