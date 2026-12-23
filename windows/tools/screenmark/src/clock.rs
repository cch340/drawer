//! Time. Everything is in Windows' performance counter, in units of 100 ns: the screen's frames
//! and the sound's packets both come stamped with it, which is what keeps them in step.

use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

/// 100 ns units in a second.
pub const SECOND: i64 = 10_000_000;

pub fn now() -> i64 {
    let (mut count, mut frequency) = (0i64, 0i64);
    // Neither fails on any Windows since XP.
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut frequency);
    }
    (count as i128 * SECOND as i128 / frequency.max(1) as i128) as i64
}

/// Turns clock time into time within the recording, leaving out the pauses. It keeps every
/// pause, because sound arrives a little after it was heard: a packet from just before a pause
/// can turn up during it.
pub struct Timeline {
    start: i64,
    pauses: Vec<(i64, Option<i64>)>,
}

impl Timeline {
    pub fn new(start: i64) -> Self {
        Timeline { start, pauses: Vec::new() }
    }

    pub fn is_paused(&self) -> bool {
        matches!(self.pauses.last(), Some((_, None)))
    }

    /// When it started.
    pub fn start(&self) -> i64 {
        self.start
    }

    pub fn is_paused_at(&self, at: i64) -> bool {
        self.pauses.iter().any(|(from, to)| at >= *from && to.is_none_or(|to| at < to))
    }

    pub fn pause(&mut self, at: i64) {
        if !self.is_paused() {
            self.pauses.push((at.max(self.start), None));
        }
    }

    pub fn resume(&mut self, at: i64) {
        if let Some((from, to @ None)) = self.pauses.last_mut() {
            *to = Some(at.max(*from));
        }
    }

    /// Where `at` falls in the recording. `None` before it started and during a pause.
    pub fn position(&self, at: i64) -> Option<i64> {
        if at < self.start {
            return None;
        }
        let mut left_out = 0;
        for (from, to) in &self.pauses {
            if at < *from {
                break;
            }
            match to {
                Some(to) if at >= *to => left_out += to - from,
                _ => return None,
            }
        }
        Some(at - self.start - left_out)
    }

    /// The recording's length if it ended at `at`.
    pub fn length(&self, at: i64) -> i64 {
        let left_out: i64 = self.pauses.iter().filter(|(from, _)| *from < at).map(|(from, to)| to.unwrap_or(at).min(at) - from).sum();
        (at - self.start - left_out).max(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_are_left_out() {
        let mut t = Timeline::new(100);
        assert_eq!(t.position(99), None);
        assert_eq!(t.position(150), Some(50));
        t.pause(200);
        assert_eq!((t.position(199), t.position(200), t.position(500)), (Some(99), None, None));
        assert_eq!(t.length(500), 100);
        t.resume(600);
        // From before, during and after the pause.
        assert_eq!((t.position(150), t.position(400), t.position(600), t.position(650)), (Some(50), None, Some(100), Some(150)));
        t.pause(700);
        t.resume(750);
        assert_eq!(t.position(800), Some(250));
        assert_eq!((t.length(150), t.length(800)), (50, 250));
    }

    #[test]
    fn pausing_twice_or_resuming_without_a_pause_does_nothing() {
        let mut t = Timeline::new(0);
        t.resume(5);
        t.pause(10);
        t.pause(20);
        t.resume(30);
        t.resume(40);
        assert_eq!(t.position(50), Some(30));
    }

    #[test]
    fn the_clock_runs() {
        let a = now();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let passed = now() - a;
        assert!((SECOND / 100..SECOND).contains(&passed), "{passed}");
    }
}
