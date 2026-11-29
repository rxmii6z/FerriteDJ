//! Minimal calendar helpers (no time zone database: dates are UTC).

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since the Unix epoch.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `(year, month, day)` of a Unix timestamp (UTC).
pub fn civil_date(timestamp: u64) -> (i64, u32, u32) {
    // Howard Hinnant's days-to-civil algorithm.
    let days = (timestamp / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// `YYYY-MM-DD` of a Unix timestamp (UTC).
pub fn date_string(timestamp: u64) -> String {
    let (y, m, d) = civil_date(timestamp);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `HH:MM` of a Unix timestamp (UTC).
pub fn time_string(timestamp: u64) -> String {
    let secs = timestamp % 86_400;
    format!("{:02}:{:02}", secs / 3_600, secs % 3_600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dates() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(date_string(951_782_400), "2000-02-29");
        assert_eq!(date_string(1_795_910_400), "2026-11-29");
        assert_eq!(time_string(1_795_910_400 + 3_600 * 13 + 60 * 7), "13:07");
    }
}
