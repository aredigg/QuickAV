//! Logging through an injected sink, so library code never prints (output discipline).

use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::LogLevel;

/// Receives log messages; the daemon writes them to standard error.
pub trait Logger: Send + Sync {
    /// Records a message at a level (`Info` or `Debug`).
    fn log(&self, level: LogLevel, message: &str);

    /// Whether messages at `level` are recorded, so callers can skip building them.
    fn enabled(&self, _level: LogLevel) -> bool {
        true
    }
}

/// Discards everything (tests, embedded use).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoLogger;

impl Logger for NoLogger {
    /// Does nothing.
    fn log(&self, _level: LogLevel, _message: &str) {}

    /// Nothing is recorded.
    fn enabled(&self, _level: LogLevel) -> bool {
        false
    }
}

/// Formats one log line: `2026-12-07T03:10:22Z info quickavd: message`.
///
/// The time is UTC, so lines from servers in different places (and around daylight
/// saving changes) compare directly. Supervisors such as `daemon(8)` and OpenRC's
/// `supervise-daemon` write output files without adding a time of their own.
#[must_use]
pub fn format_line(time: SystemTime, level: LogLevel, program: &str, message: &str) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let (year, month, day) = civil_from_days(seconds / 86_400);
    let of_day = seconds % 86_400;
    let level = match level {
        LogLevel::Off => "off",
        LogLevel::Info => "info",
        LogLevel::Debug => "debug",
    };
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z {level} {program}: {message}",
        of_day / 3600,
        of_day % 3600 / 60,
        of_day % 60
    )
}

/// Converts days since 1970-01-01 to a (year, month, day) date in the proleptic
/// Gregorian calendar (Howard Hinnant's `civil_from_days`, for days ≥ 0).
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// Unit tests for the line format.
#[cfg(test)]
mod tests {
    use super::{LogLevel, civil_from_days, format_line};
    use std::time::{Duration, UNIX_EPOCH};

    /// Known dates, including leap days and century rules.
    #[test]
    fn dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(20_794), (2026, 12, 7));
        assert_eq!(civil_from_days(47_541), (2100, 3, 1));
    }

    /// Time, level, program and message.
    #[test]
    fn line() {
        let time = UNIX_EPOCH + Duration::from_secs(20_794 * 86_400 + 3 * 3600 + 10 * 60 + 22);
        assert_eq!(
            format_line(time, LogLevel::Debug, "quickavd", "GET / 404"),
            "2026-12-07T03:10:22Z debug quickavd: GET / 404"
        );
    }
}
