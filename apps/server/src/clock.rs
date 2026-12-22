//! The server's wall clock: Unix seconds, as sessions, tasks and schedules keep time, and the UTC
//! dates they are written as.

use std::time::{SystemTime, UNIX_EPOCH};

/// Unix seconds now; a clock set before the epoch reads as the epoch.
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Unix milliseconds now, as `now` reads the clock.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The civil date of `days` since the Unix epoch: year, month, day (Howard Hinnant's
/// civil-from-days algorithm: no date crate needed).
pub(crate) fn civil(days: u64) -> (i64, u32, u32) {
    // A count of days is far below i64::MAX: the cast keeps it.
    let z = days.cast_signed() + 719_468;
    let era = z / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    // The algorithm keeps them in 1..=31 and 1..=12.
    let day = u32::try_from(day_of_year - (153 * shifted_month + 2) / 5 + 1).unwrap_or(1);
    let month = u32::try_from(if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    })
    .unwrap_or(1);
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// `2026-10-22` for Unix seconds, in UTC.
pub(crate) fn date(unix: u64) -> String {
    let (year, month, day) = civil(unix / 86_400);
    format!("{year:04}-{month:02}-{day:02}")
}

/// `2026-10-27T14:55:01.123Z`, the instant `at` in UTC as RFC 3339 writes it; one before the epoch
/// is the epoch.
pub(crate) fn stamp(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs();
    let (hour, minute, second) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    let (date, ms) = (date(seconds), since.subsec_millis());
    format!("{date}T{hour:02}:{minute:02}:{second:02}.{ms:03}Z")
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod tests;
