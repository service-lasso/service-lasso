//! Calendar calculations use UTC instants plus explicit embedded IANA zones.
//! Resolve wall candidates ourselves so DST policy never inherits parser defaults.
use crate::{Result, error};
use chrono::{DateTime, Datelike, LocalResult, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use croner::{
    Cron,
    parser::{CronParser, Seconds, Year},
};

fn invalid() -> crate::PlanError {
    error(
        "unsupported_schedule",
        "invalid calendar schedule or timezone",
    )
}
fn instant(ms: u64) -> Result<DateTime<Utc>> {
    i64::try_from(ms)
        .ok()
        .and_then(DateTime::from_timestamp_millis)
        .ok_or_else(invalid)
}
fn parse(expression: &str, timezone: &str) -> Result<(Cron, Tz)> {
    if expression.len() > 128 || expression.split_whitespace().count() != 5 || timezone.len() > 128
    {
        return Err(invalid());
    }
    let zone = timezone.parse::<Tz>().map_err(|_| invalid())?;
    let cron = CronParser::builder()
        .seconds(Seconds::Disallowed)
        .year(Year::Disallowed)
        .build()
        .parse(expression)
        .map_err(|_| invalid())?;
    Ok((cron, zone))
}
fn earlier(result: LocalResult<DateTime<Tz>>) -> Option<DateTime<Tz>> {
    match result {
        LocalResult::Single(d) => Some(d),
        LocalResult::Ambiguous(a, b) => Some(a.min(b)),
        LocalResult::None => None,
    }
}
pub fn validate(expression: &str, timezone: &str) -> Result<()> {
    parse(expression, timezone).map(|_| ())
}
pub fn matches(expression: &str, timezone: &str, ms: u64) -> Result<bool> {
    let (cron, zone) = parse(expression, timezone)?;
    let utc = instant(ms)?;
    let local = utc.with_timezone(&zone).naive_local();
    if local.second() != 0 || local.nanosecond() != 0 {
        return Ok(false);
    }
    let wall = DateTime::<Utc>::from_naive_utc_and_offset(local, Utc);
    Ok(earlier(zone.from_local_datetime(&local))
        .is_some_and(|d| d.timestamp_millis() == utc.timestamp_millis())
        && cron.is_time_matching(&wall).map_err(|_| invalid())?)
}
pub fn next(expression: &str, timezone: &str, after_ms: u64) -> Result<u64> {
    let (_, zone) = parse(expression, timezone)?;
    let after = instant(after_ms)?;
    let local = after.with_timezone(&zone).naive_local();
    let first_year = local.year();
    let last_year = first_year
        .checked_add(8)
        .filter(|y| *y <= croner::YEAR_UPPER_LIMIT)
        .ok_or_else(invalid)?;
    // Constrain the parser's search rather than searching arbitrarily far for
    // impossible dates. Eight years includes the Gregorian century leap gap.
    let bounded = format!("0 {expression} {first_year}-{last_year}");
    let cron = CronParser::builder()
        .seconds(Seconds::Required)
        .year(Year::Required)
        .build()
        .parse(&bounded)
        .map_err(|_| invalid())?;
    let mut wall = DateTime::<Utc>::from_naive_utc_and_offset(local, Utc);
    for _ in 0..2881 {
        // More than the largest historical 24-hour civil gap.
        wall = cron
            .find_next_occurrence(&wall, false)
            .map_err(|_| error("schedule_exhausted", "no bounded next occurrence"))?;
        if let Some(candidate) = earlier(zone.from_local_datetime(&wall.naive_utc()))
            && candidate.timestamp_millis() > after.timestamp_millis()
        {
            return u64::try_from(candidate.timestamp_millis()).map_err(|_| invalid());
        }
    }
    Err(error(
        "schedule_exhausted",
        "calendar transition search limit",
    ))
}
