//! Things to do later: menu delays, countdowns, delayed captures.

use std::time::Instant;

pub struct Scheduler<T> {
    items: Vec<(Instant, T)>,
}

impl<T> Default for Scheduler<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Scheduler<T> {
    pub fn new() -> Self {
        Scheduler { items: Vec::new() }
    }

    pub fn add(&mut self, at: Instant, item: T) {
        let index = self.items.partition_point(|(t, _)| *t <= at);
        self.items.insert(index, (at, item));
    }

    /// Removes and returns everything due by `now`, earliest first.
    pub fn pop_due(&mut self, now: Instant) -> Vec<T> {
        let due = self.items.partition_point(|(t, _)| *t <= now);
        self.items.drain(..due).map(|(_, item)| item).collect()
    }

    pub fn next(&self) -> Option<Instant> {
        self.items.first().map(|(t, _)| *t)
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn scheduler_pops_due_in_order() {
        let t0 = Instant::now();
        let mut s = Scheduler::new();
        s.add(t0 + ms(30), 'b');
        s.add(t0 + ms(10), 'a');
        s.add(t0 + ms(15), 'c');
        assert_eq!(s.pop_due(t0 + ms(20)), vec!['a', 'c']);
        assert_eq!(s.next(), Some(t0 + ms(30)));
        assert_eq!(s.pop_due(t0 + ms(40)), vec!['b']);
        assert_eq!(s.next(), None);
    }
}
