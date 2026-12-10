//! Date ranges: the `--since`/`--until` flags (ISO `YYYY-MM-DD`, both
//! inclusive) and their split into the windows Awin answers for one call.
//!
//! Awin's transaction list takes at most 31 days per call, so a longer range
//! becomes consecutive windows of at most [`MAX_WINDOW_DAYS`] calendar days,
//! each from 00:00:00 on its first day to 23:59:59 on its last, with no gap
//! and no overlap between them.

use pk_cli_core::dates::{self, Civil};
use pk_cli_core::CliError;

/// The most calendar days one transactions call covers. 31 whole days would
/// run from 00:00:00 to 23:59:59 thirty days later plus a day, which is over
/// Awin's limit; 31 days counted inclusively is 30 days 23:59:59 long.
pub const MAX_WINDOW_DAYS: i64 = 31;

/// An inclusive range of calendar dates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateRange {
    pub since: Civil,
    pub until: Civil,
}

impl DateRange {
    /// From the flags. `--until` defaults to today (UTC) and `--since` to
    /// `default_days` days before `--until`, counted inclusively. Malformed
    /// or inverted dates are usage errors.
    pub fn from_flags(
        since: Option<&str>,
        until: Option<&str>,
        default_days: i64,
    ) -> Result<DateRange, CliError> {
        let until = match until {
            Some(u) => parse(u, "--until")?,
            None => dates::today(),
        };
        let since = match since {
            Some(s) => parse(s, "--since")?,
            None => add_days(until, 1 - default_days.max(1)),
        };
        if since > until {
            return Err(CliError::Usage(format!(
                "--since {} is after --until {}",
                dates::fmt_iso(since),
                dates::fmt_iso(until)
            )));
        }
        Ok(DateRange { since, until })
    }

    /// How many calendar days the range covers, both ends included.
    pub fn days(&self) -> i64 {
        days_from_civil(self.until) - days_from_civil(self.since) + 1
    }

    /// Consecutive windows of at most `max_days` days covering the range,
    /// oldest first.
    pub fn windows(&self, max_days: i64) -> Vec<DateRange> {
        let max_days = max_days.max(1);
        let end = days_from_civil(self.until);
        let mut start = days_from_civil(self.since);
        let mut out = Vec::new();
        while start <= end {
            let stop = (start + max_days - 1).min(end);
            out.push(DateRange {
                since: civil_from_days(start),
                until: civil_from_days(stop),
            });
            start = stop + 1;
        }
        out
    }

    pub fn since_iso(&self) -> String {
        dates::fmt_iso(self.since)
    }

    pub fn until_iso(&self) -> String {
        dates::fmt_iso(self.until)
    }
}

fn parse(s: &str, flag: &str) -> Result<Civil, CliError> {
    dates::parse_iso(s)
        .map_err(|_| CliError::Usage(format!("{flag} `{s}` is not a date; give it as YYYY-MM-DD")))
}

/// `day` moved by `n` days (negative for earlier).
pub fn add_days(day: Civil, n: i64) -> Civil {
    civil_from_days(days_from_civil(day) + n)
}

/// Days since 1970-01-01 for a civil date: Howard Hinnant's
/// `days_from_civil`, the inverse of the `civil_from_days` cli-common keeps
/// private (it exposes the conversion only through Unix seconds).
fn days_from_civil((y, m, d): Civil) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> Civil {
    dates::civil_from_unix(days * 86_400)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(since: &str, until: &str) -> DateRange {
        DateRange::from_flags(Some(since), Some(until), 30).unwrap()
    }

    #[test]
    fn days_round_trip_through_the_shared_conversion() {
        for day in [
            (1970, 1, 1),
            (2000, 2, 29),
            (2024, 2, 29),
            (2026, 12, 31),
            (2027, 1, 1),
            (1969, 12, 31),
        ] {
            assert_eq!(civil_from_days(days_from_civil(day)), day, "{day:?}");
        }
        assert_eq!(days_from_civil((1970, 1, 1)), 0);
        assert_eq!(add_days((2026, 2, 28), 1), (2026, 3, 1));
        assert_eq!(add_days((2024, 2, 28), 1), (2024, 2, 29));
        assert_eq!(add_days((2027, 1, 1), -1), (2026, 12, 31));
    }

    #[test]
    fn a_short_range_is_one_window() {
        let r = range("2026-11-01", "2026-11-30");
        assert_eq!(r.days(), 30);
        assert_eq!(r.windows(MAX_WINDOW_DAYS), vec![r]);
        let one = range("2026-11-05", "2026-11-05");
        assert_eq!(one.days(), 1);
        assert_eq!(one.windows(MAX_WINDOW_DAYS), vec![one]);
    }

    #[test]
    fn exactly_thirty_one_days_is_one_window() {
        let r = range("2026-01-01", "2026-01-31");
        assert_eq!(r.days(), 31);
        assert_eq!(r.windows(MAX_WINDOW_DAYS).len(), 1);
    }

    #[test]
    fn a_long_range_splits_without_gaps_or_overlap() {
        let r = range("2026-01-01", "2026-04-15");
        let w = r.windows(MAX_WINDOW_DAYS);
        let iso: Vec<(String, String)> = w.iter().map(|w| (w.since_iso(), w.until_iso())).collect();
        assert_eq!(
            iso,
            vec![
                ("2026-01-01".into(), "2026-01-31".into()),
                ("2026-02-01".into(), "2026-03-03".into()),
                ("2026-03-04".into(), "2026-04-03".into()),
                ("2026-04-04".into(), "2026-04-15".into()),
            ]
        );
        for pair in w.windows(2) {
            assert_eq!(add_days(pair[0].until, 1), pair[1].since);
        }
        assert!(w.iter().all(|w| w.days() <= MAX_WINDOW_DAYS));
        assert_eq!(w.iter().map(DateRange::days).sum::<i64>(), r.days());
    }

    #[test]
    fn a_year_crosses_a_leap_day() {
        let r = range("2024-01-01", "2024-12-31");
        assert_eq!(r.days(), 366);
        let w = r.windows(MAX_WINDOW_DAYS);
        assert_eq!(w.len(), 12);
        assert_eq!(w.last().unwrap().until, (2024, 12, 31));
    }

    #[test]
    fn defaults_and_refusals() {
        let r = DateRange::from_flags(None, Some("2026-12-10"), 30).unwrap();
        assert_eq!(r.since_iso(), "2026-11-11");
        assert_eq!(r.days(), 30);
        for (since, until) in [
            (Some("2026-12-10"), Some("2026-12-01")),
            (Some("12/01/2026"), None),
            (None, Some("2026-13-01")),
        ] {
            let e = DateRange::from_flags(since, until, 30).unwrap_err();
            assert_eq!(e.exit_code(), 2, "{since:?} {until:?}");
        }
    }
}
