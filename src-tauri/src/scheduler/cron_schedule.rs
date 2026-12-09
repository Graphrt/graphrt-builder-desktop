//! Cron expression evaluation in an IANA time zone.
//!
//! Expressions use the `cron` crate syntax: 6 or 7 space-separated fields with
//! **seconds first** and an optional year last:
//!
//! ```text
//! sec  min  hour  day-of-month  month  day-of-week  [year]
//! 0    0    9     *             *      Mon-Fri
//! ```
//!
//! Day-of-week numbering differs from Unix cron: here `1` is Sunday and `7` is
//! Saturday (Unix uses `0`/`7` for Sunday, `1` for Monday). Names avoid the
//! confusion and are the recommended form: `Mon-Fri`, `Sat,Sun`, `Mon,Wed,Fri`.
//! Month names (`Jan`, `May-Aug`) work too. Five-field Unix expressions are
//! rejected rather than guessed, because silently shifting day numbers would
//! run schedules on the wrong day.
//!
//! The day-of-month field may be `W#N`, the Nth working day (Monday to Friday) of the month, as graphrt's schedules
//! write it (`0 0 8 W#2 * *`: 08:00 on the 2nd working day, N from 1 to 23). Public holidays are not known: a working
//! day is a weekday. `W2`, `2W`, `15W` and `LW` are refused, as graphrt refuses them.
//!
//! Daylight saving: a local time that does not exist (spring forward) is
//! skipped that day; times are always computed in the zone's local clock, so
//! "09:00" stays 09:00 local on both sides of a transition.

use std::str::FromStr;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use cron::Schedule;

use crate::error::{AppError, AppResult};

const EXAMPLE_EXPRESSION: &str = "0 0 9 * * Mon-Fri";

/// A parsed cron schedule bound to its time zone.
#[derive(Debug, Clone)]
pub struct ZonedSchedule {
    schedule: Schedule,
    timezone: Tz,
    /// `W#N` in the day-of-month field: only the Nth working day of a month fires.
    working_day: Option<u32>,
}

impl ZonedSchedule {
    /// Parses and validates an expression and IANA zone name.
    ///
    /// @throws AppError::Schedule - when the expression or the zone is invalid
    pub fn parse(cron_expression: &str, timezone: &str) -> AppResult<Self> {
        let (expression, working_day) = split_working_day(cron_expression)?;
        let schedule = parse_cron_expression(&expression)?;
        let timezone = parse_timezone(timezone)?;
        Ok(Self { schedule, timezone, working_day })
    }

    /// The first fire time strictly after `after`, in UTC; `None` if the schedule has ended.
    pub fn next_fire_after(&self, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.fire_times_after(after).next()
    }

    /// Fire times strictly after `after`, in UTC.
    pub fn fire_times_after(&self, after: DateTime<Utc>) -> impl Iterator<Item = DateTime<Utc>> + '_ {
        let zoned_after = after.with_timezone(&self.timezone);
        let (zone, working_day) = (self.timezone, self.working_day);
        self.schedule
            .after(&zoned_after)
            .filter(move |fire_time| {
                working_day.is_none_or(|nth| is_nth_working_day(fire_time.with_timezone(&zone).date_naive(), nth))
            })
            .map(|fire_time| fire_time.with_timezone(&Utc))
    }
}

/// The expression with `W#N` of its day-of-month field read out (that field becomes `*`), and N.
fn split_working_day(cron_expression: &str) -> AppResult<(String, Option<u32>)> {
    let mut fields: Vec<String> = cron_expression.split_whitespace().map(str::to_owned).collect();
    let Some(day) = fields.get(3).cloned() else { return Ok((cron_expression.to_owned(), None)) };
    let upper = day.to_uppercase();
    if let Some(number) = upper.strip_prefix("W#") {
        let nth = number.parse::<u32>().ok().filter(|nth| (1..=MAX_WORKING_DAY).contains(nth)).ok_or_else(|| {
            AppError::Schedule(format!(
                "`{day}` is not a working day of the month: write W#N with N from 1 to {MAX_WORKING_DAY}"
            ))
        })?;
        fields[3] = "*".to_owned();
        return Ok((fields.join(" "), Some(nth)));
    }
    if upper.contains('W') {
        return Err(AppError::Schedule(format!(
            "`{day}` is not a schedule: for the Nth working day of the month write W#N (for example `W#2`)"
        )));
    }
    Ok((cron_expression.to_owned(), None))
}

/// Most working days a month has (a month of 31 days holds 23 at most).
const MAX_WORKING_DAY: u32 = 23;

/// Whether `date` is the `nth` Monday-to-Friday day of its month.
fn is_nth_working_day(date: chrono::NaiveDate, nth: u32) -> bool {
    use chrono::{Datelike, Weekday};
    let working = |day: chrono::NaiveDate| !matches!(day.weekday(), Weekday::Sat | Weekday::Sun);
    if !working(date) {
        return false;
    }
    let first = date.with_day(1).unwrap_or(date);
    let before = first.iter_days().take_while(|day| *day < date).filter(|day| working(*day)).count();
    before as u32 + 1 == nth
}

fn parse_cron_expression(cron_expression: &str) -> AppResult<Schedule> {
    let trimmed_expression = cron_expression.trim();
    let field_count = trimmed_expression.split_whitespace().count();
    if !(6..=7).contains(&field_count) {
        return Err(AppError::Schedule(format!(
            "cron expression \"{trimmed_expression}\" has {field_count} fields; expected 6 or 7 \
             (seconds first, optional year last), e.g. \"{EXAMPLE_EXPRESSION}\""
        )));
    }
    Schedule::from_str(trimmed_expression).map_err(|error| {
        AppError::Schedule(format!(
            "invalid cron expression \"{trimmed_expression}\": {error}. \
             Use seconds first and day names for weekdays, e.g. \"{EXAMPLE_EXPRESSION}\""
        ))
    })
}

fn parse_timezone(timezone: &str) -> AppResult<Tz> {
    let trimmed_timezone = timezone.trim();
    trimmed_timezone.parse::<Tz>().map_err(|_| {
        AppError::Schedule(format!(
            "unknown time zone \"{trimmed_timezone}\"; use an IANA name such as \"Asia/Jakarta\" or \"UTC\""
        ))
    })
}

/// Formats a fire time the way every timestamp column stores it.
pub fn format_fire_time(fire_time: DateTime<Utc>) -> String {
    fire_time.to_rfc3339()
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn utc(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, hour, minute, 0).unwrap()
    }

    #[test]
    fn rejects_five_field_unix_expression() {
        let error = ZonedSchedule::parse("0 9 * * 1-5", "UTC").unwrap_err();
        assert!(matches!(&error, AppError::Schedule(message) if message.contains("expected 6 or 7")));
    }

    #[test]
    fn day_numbers_start_at_sunday() {
        // 2026-11-20 is a Friday; "2" in the cron crate is Monday.
        let schedule = ZonedSchedule::parse("0 0 9 * * 2", "UTC").unwrap();
        let next = schedule.fire_times_after(utc(2026, 11, 20, 12, 0)).next().unwrap();
        assert_eq!(next, utc(2026, 11, 23, 9, 0));
    }

    #[test]
    fn the_nth_working_day_of_the_month_fires_once_a_month_on_a_weekday() {
        // 2026-11: the 1st is a Sunday, so the 2nd working day is Tuesday the 3rd; 2026-12: the 1st is a Tuesday and
        // the 2nd working day is Wednesday the 2nd; 2027-01: the 1st is a Friday (the first working day, holidays are
        // not known) and the 2nd working day is Monday the 4th.
        let schedule = ZonedSchedule::parse("0 0 8 W#2 * *", "Asia/Jakarta").unwrap();
        let fires: Vec<DateTime<Utc>> = schedule.fire_times_after(utc(2026, 10, 31, 0, 0)).take(3).collect();
        assert_eq!(fires, [utc(2026, 11, 3, 1, 0), utc(2026, 12, 2, 1, 0), utc(2027, 1, 4, 1, 0)]);
        let first = ZonedSchedule::parse("0 30 7 W#1 * *", "UTC").unwrap();
        assert_eq!(first.fire_times_after(utc(2026, 10, 31, 0, 0)).next().unwrap(), utc(2026, 11, 2, 7, 30));
    }

    #[test]
    fn only_w_hash_n_is_a_working_day_of_the_month() {
        for refused in
            ["0 0 8 W2 * *", "0 0 8 2W * *", "0 0 8 15W * *", "0 0 8 LW * *", "0 0 8 W#0 * *", "0 0 8 W#24 * *"]
        {
            assert!(ZonedSchedule::parse(refused, "UTC").is_err(), "{refused}");
        }
        assert!(ZonedSchedule::parse("0 0 8 W#23 * *", "UTC").is_ok());
    }

    #[test]
    fn fire_times_are_strictly_after() {
        let schedule = ZonedSchedule::parse("0 0 9 * * *", "UTC").unwrap();
        let next = schedule.fire_times_after(utc(2026, 11, 20, 9, 0)).next().unwrap();
        assert_eq!(next, utc(2026, 11, 21, 9, 0));
    }
}
