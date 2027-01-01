// SPDX-License-Identifier: CC0-1.0

//! A DeploymentWindow describes *membership* at the instant a stage is entered.
//! Convert that instant once. Iterating over future UTC occurrences could skip
//! the repeated hour at the end of daylight saving time.
//! https://docs.aws.amazon.com/codepipeline/latest/userguide/rule-reference-DeploymentWindow.html

use std::collections::BTreeMap;
use std::time::SystemTime;

use chrono::{DateTime, Datelike, Utc};
use chrono_tz::Tz;
use service_common::schedule_expression::cron_dialect::{self, Dialect};

const FIRST_YEAR: u32 = 1970;
const LAST_YEAR: u32 = 2199;

fn number(field: &str) -> Option<u32> {
    if !field.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    field.parse().ok()
}

/// CodePipeline supports years up to 2199, beyond the cron library's year table.
/// Validate each list member, including terms after an otherwise matching one.
fn includes_year(field: &str, year: u32) -> Option<bool> {
    let mut matched = false;
    for member in field.split(',') {
        let (range, stride) = match member.split_once('/') {
            Some((r, step)) => (r, number(step).filter(|n| *n > 0)?),
            None => (member, 1),
        };
        let (low, high) = if range == "*" {
            (FIRST_YEAR, LAST_YEAR)
        } else if let Some((a, b)) = range.split_once('-') {
            (number(a)?, number(b)?)
        } else {
            let start = number(range)?;
            (
                start,
                if member.contains('/') {
                    LAST_YEAR
                } else {
                    start
                },
            )
        };
        if low < FIRST_YEAR || high > LAST_YEAR || low > high {
            return None;
        }
        matched |= (low..=high).contains(&year) && (year - low).is_multiple_of(stride);
    }
    Some(matched)
}

/// The service documents the seconds placeholder as N/A and uses 0 in its
/// example. Both 0 and * cover the named minute. Unsupported forms yield
/// no verdict, which remains distinguishable from a real calendar rejection.
pub(super) fn contains(config: &BTreeMap<String, String>, now: SystemTime) -> Option<bool> {
    let zone = config
        .get("TimeZone")
        .map_or("UTC", String::as_str)
        .parse::<Tz>()
        .ok()?;
    let at = DateTime::<Utc>::from(now).with_timezone(&zone);
    let cron = config.get("Cron")?.to_ascii_uppercase();
    let mut fields = cron.split_ascii_whitespace();
    if !matches!(fields.next()?, "0" | "*") {
        return None;
    }
    let minute = fields.next()?;
    let hour = fields.next()?;
    let day = fields.next()?;
    let month = fields.next()?;
    let weekday = fields.next()?;
    let year = fields.next().unwrap_or("*");
    if fields.next().is_some() {
        return None;
    }
    let year_ok = includes_year(year, u32::try_from(at.year()).ok()?)?;
    // L-n is a day-of-month offset in the CodePipeline dialect.
    let (day, offset_ok) = if let Some(offset) = day.strip_prefix("L-") {
        let delta = number(offset).filter(|d| *d <= 30)?;
        let month_end = cron_dialect::last_day_of_month(at.naive_local().and_utc());
        ("*", at.day() + delta == month_end)
    } else {
        (day, true)
    };
    let calendar = cron_dialect::read(
        &[minute, hour, day, month, weekday, "*"],
        Dialect {
            step_from_the_start: false,
            wrap_around_ranges: false,
            last_day_of_the_week: true,
        },
    )?;
    Some(year_ok && offset_ok && calendar.matches_recurring_minute(&at))
}
