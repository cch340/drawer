//! This PC's time zone.

use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx};

/// How many seconds local time is ahead of UTC at a moment in UTC (seconds since 1970), by the
/// rules for summer time of that year. 0 when Windows can't say (before 1601, say).
pub fn local_offset(utc: i64) -> i64 {
    use windows::Win32::Foundation::FILETIME;
    // FILETIME counts 100 ns from 1601.
    const TO_1970: i64 = 11_644_473_600;
    let Some(ticks) = utc.checked_add(TO_1970).and_then(|s| s.checked_mul(10_000_000)).filter(|t| *t >= 0) else { return 0 };
    let from = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut there, mut here, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
    // SAFETY: plain conversions between local variables.
    let ok = unsafe {
        FileTimeToSystemTime(&from, &mut there).is_ok()
            && SystemTimeToTzSpecificLocalTimeEx(None, &there, &mut here).is_ok()
            && SystemTimeToFileTime(&here, &mut local).is_ok()
    };
    if !ok {
        return 0;
    }
    let local = (i64::from(local.dwHighDateTime) << 32) | i64::from(local.dwLowDateTime);
    // To the second: SYSTEMTIME keeps milliseconds, and `ticks` is whole seconds.
    (local - ticks) / 10_000_000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_offset_is_whole_quarter_hours_and_agrees_with_the_clock() {
        for utc in [0, 1_766_534_400, 4_102_444_800] {
            let offset = local_offset(utc);
            assert!(offset % 900 == 0 && offset.abs() <= 14 * 3600, "{offset}");
        }
        assert_eq!(local_offset(i64::MIN), 0);
        let utc = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let minute = (utc + local_offset(utc)).rem_euclid(86_400) / 60;
        let now = crate::files::LocalTime::now();
        let clock = i64::from(now.hour) * 60 + i64::from(now.minute);
        assert!((clock - minute).rem_euclid(1440) <= 1, "{clock} and {minute}");
    }
}
