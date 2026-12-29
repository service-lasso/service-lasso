//! Reference-compatible stopped-install mode and wall-clock window policy.
use super::*;
use chrono::{DateTime, Datelike, Local, Timelike, Utc};
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Window {
    start: String,
    end: String,
    timezone: Option<String>,
    days: Option<Vec<String>>,
}
fn minute(text: &str) -> Result<u32> {
    ensure!(
        text.len() == 5
            && text.as_bytes()[2] == b':'
            && text
                .bytes()
                .enumerate()
                .all(|(i, b)| i == 2 || b.is_ascii_digit()),
        "invalid update window"
    );
    let hour: u32 = text[..2].parse()?;
    let minute: u32 = text[3..].parse()?;
    ensure!(hour < 24 && minute < 60, "invalid update window");
    Ok(hour * 60 + minute)
}
pub(super) fn window_allows(policy: &V, now: DateTime<Utc>) -> Result<bool> {
    let Some(window) = policy.get("installWindow") else {
        return Ok(true);
    };
    let window: Window = serde_json::from_value(window.clone())?;
    let start = minute(&window.start)?;
    let end = minute(&window.end)?;
    let (day, clock) = if let Some(zone) = window.timezone {
        let zone: chrono_tz::Tz = zone.parse()?;
        let time = now.with_timezone(&zone);
        (
            time.weekday().num_days_from_sunday() as usize,
            time.hour() * 60 + time.minute(),
        )
    } else {
        let time = now.with_timezone(&Local);
        (
            time.weekday().num_days_from_sunday() as usize,
            time.hour() * 60 + time.minute(),
        )
    };
    let names = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
    let days = window
        .days
        .unwrap_or_else(|| names.iter().map(|s| s.to_string()).collect());
    ensure!(
        days.len() <= 7 && days.iter().all(|s| names.contains(&s.as_str())),
        "invalid update days"
    );
    let includes = |n: usize| days.iter().any(|s| s == names[n]);
    Ok(if start == end {
        includes(day)
    } else if start < end {
        includes(day) && clock >= start && clock < end
    } else {
        (includes(day) && clock >= start) || (includes((day + 6) % 7) && clock < end)
    })
}
pub(super) fn install_allowed(manifest: &V, force: bool, now: DateTime<Utc>) -> Result<()> {
    ensure!(
        manifest.get("hooks").is_none(),
        "update hooks require explicit orchestration"
    );
    if !force {
        ensure!(
            manifest["updates"]["mode"] == "install",
            "update mode defers install"
        );
        ensure!(
            window_allows(&manifest["updates"], now)?,
            "update window defers install"
        );
    }
    Ok(())
}
#[test]
fn zoned_and_overnight_days_match_reference_boundaries() {
    let at = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
    let window = json!({"installWindow":{"start":"23:00","end":"02:00","timezone":"Asia/Kathmandu","days":["mon"]}});
    assert!(window_allows(&window, at("2026-12-28T17:15:00Z")).unwrap());
    assert!(window_allows(&window, at("2026-12-28T19:00:00Z")).unwrap());
    assert!(!window_allows(&window, at("2026-12-28T20:15:00Z")).unwrap());
    assert!(!window_allows(&window, at("2026-12-27T19:00:00Z")).unwrap());
    let all =
        json!({"installWindow":{"start":"12:00","end":"12:00","timezone":"UTC","days":["mon"]}});
    assert!(window_allows(&all, at("2026-12-28T00:00:00Z")).unwrap());
    assert!(!window_allows(&all, at("2026-12-29T00:00:00Z")).unwrap());
    for malformed in [
        json!({"start":"24:00","end":"01:00"}),
        json!({"start":"0:00","end":"01:00"}),
        json!({"start":"00:00","end":"01:00","timezone":"Not/AZone"}),
    ] {
        assert!(
            window_allows(
                &json!({"installWindow":malformed}),
                at("2026-12-28T00:00:00Z")
            )
            .is_err()
        );
    }
}
