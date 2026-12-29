use chrono::DateTime;
use lasso_workflows::{automation::Schedule, calendar};
fn ms(s: &str) -> u64 {
    DateTime::parse_from_rfc3339(s).unwrap().timestamp_millis() as u64
}
fn next(expr: &str, zone: &str, start: &str, want: &str) {
    let due = calendar::next(expr, zone, ms(start)).unwrap();
    assert_eq!(due, ms(want));
    assert!(calendar::matches(expr, zone, due).unwrap());
}
#[test]
fn irregular_steps_ranges_lists_names_and_century_leap_dates() {
    next(
        "*/7 * * * *",
        "UTC",
        "2026-12-23T00:56:00Z",
        "2026-12-23T01:00:00Z",
    );
    next(
        "15,45 9-17 * JAN,DEC MON-FRI",
        "UTC",
        "2026-12-25T17:45:00Z",
        "2026-12-28T09:15:00Z",
    );
    next(
        "0 0 29 FEB *",
        "UTC",
        "2096-02-29T00:00:00Z",
        "2104-02-29T00:00:00Z",
    );
    next(
        "0 9 * * MON#2",
        "UTC",
        "2026-12-15T00:00:00Z",
        "2027-01-11T09:00:00Z",
    );
}
#[test]
fn dst_gap_skips_and_repeated_wall_times_use_earlier_once() {
    next(
        "30 2 * * *",
        "America/New_York",
        "2026-03-07T07:30:00Z",
        "2026-03-09T06:30:00Z",
    );
    next(
        "30 1 * * *",
        "America/New_York",
        "2026-11-01T04:00:00Z",
        "2026-11-01T05:30:00Z",
    );
    next(
        "30 1 * * *",
        "America/New_York",
        "2026-11-01T05:30:00Z",
        "2026-11-02T06:30:00Z",
    );
    next(
        "30 1 * * *",
        "America/New_York",
        "2026-11-01T06:00:00Z",
        "2026-11-02T06:30:00Z",
    );
    assert!(
        !calendar::matches("30 1 * * *", "America/New_York", ms("2026-11-01T06:30:00Z")).unwrap()
    );
    next(
        "15 2 * * *",
        "Australia/Lord_Howe",
        "2026-10-03T14:00:00Z",
        "2026-10-04T15:15:00Z",
    );
}
#[test]
fn bounded_calendar_grammar_explicit_zones_and_due_validation_fail_closed() {
    for expression in [
        "arbitrary",
        "* * * * * * 2026",
        "60 * * * * *",
        "*/0 * * * * *",
        "@daily",
        "*/0 * * * *",
        "60 * * * *",
    ] {
        assert!(calendar::validate(expression, "UTC").is_err());
    }
    assert!(calendar::validate("* * * * *", "host/local").is_err());
    assert!(calendar::next("0 0 30 FEB *", "UTC", ms("2026-01-01T00:00:00Z")).is_err());
    let schedule = Schedule::Cron {
        expression: "30 1 * * *".into(),
        timezone: "America/New_York".into(),
    };
    schedule.validate_due(ms("2026-11-01T05:30:00Z")).unwrap();
    assert!(schedule.validate_due(ms("2026-11-01T06:30:00Z")).is_err());
}
#[test]
fn second_slots_remain_strict_across_gaps_folds_and_reopen() {
    let every = "* * * * * *";
    next(
        every,
        "UTC",
        "2026-01-01T00:00:00.999Z",
        "2026-01-01T00:00:01Z",
    );
    next(
        "*/7 * * * * *",
        "UTC",
        "2026-01-01T00:00:56Z",
        "2026-01-01T00:01:00Z",
    );
    next(
        "1,12,57 15 9 * JAN MON-FRI",
        "UTC",
        "2026-01-01T09:15:01Z",
        "2026-01-01T09:15:12Z",
    );
    next(
        every,
        "America/New_York",
        "2026-03-08T06:59:59Z",
        "2026-03-08T07:00:00Z",
    );
    next(
        every,
        "America/New_York",
        "2026-11-01T05:59:59Z",
        "2026-11-01T07:00:00Z",
    );
    next(
        every,
        "America/New_York",
        "2026-11-01T06:01:03Z",
        "2026-11-01T07:00:00Z",
    );
    next(
        every,
        "Australia/Lord_Howe",
        "2026-04-04T15:01:01Z",
        "2026-04-04T15:30:00Z",
    );
    next(
        every,
        "Pacific/Apia",
        "2011-12-30T09:59:59Z",
        "2011-12-30T10:00:00Z",
    );
    assert!(!calendar::matches(every, "UTC", ms("2026-01-01T00:00:00.001Z")).unwrap());
    assert!(!calendar::matches(every, "America/New_York", ms("2026-11-01T06:01:03Z")).unwrap());
    assert!(!calendar::matches("* * * * *", "UTC", ms("2026-01-01T00:00:01Z")).unwrap());
}
