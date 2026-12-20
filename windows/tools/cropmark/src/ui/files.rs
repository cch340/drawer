//! Screenshot file names: "Screenshot 2026-11-30 at 21.05.09.png", numbered when taken.

pub use drawer_win::files::{LocalTime, unique_path};

pub fn screenshot_file_name(t: &LocalTime) -> String {
    format!(
        "Screenshot {:04}-{:02}-{:02} at {:02}.{:02}.{:02}.png",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_format() {
        let t = LocalTime { year: 2026, month: 11, day: 30, hour: 21, minute: 5, second: 9, weekday: 1 };
        assert_eq!(screenshot_file_name(&t), "Screenshot 2026-11-30 at 21.05.09.png");
    }
}
