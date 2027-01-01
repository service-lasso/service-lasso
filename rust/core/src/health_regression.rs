//! Read-only projections of supplied previous-writer health histories.
//! This module has no authority to select a file or record an observation.
use anyhow::{Result, ensure};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct History {
    service_id: String,
    updated_at: String,
    transitions: Vec<Transition>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Transition {
    service_id: String,
    status: Status,
    check_type: String,
    reason: String,
    at: String,
    // These fields are not safe for diagnostics, even when the source writer
    // already applied its own sanitization.
    #[serde(skip_serializing, rename = "detail")]
    _detail: String,
    #[serde(skip_serializing, rename = "observed")]
    _observed: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Status {
    Healthy,
    Unhealthy,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Service {
    service_id: String,
    transition_count: usize,
    first_failure: Option<Transition>,
    latest_state: Option<Transition>,
    flapping_count: usize,
    impacted: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    service_count: usize,
    impacted_service_ids: Vec<String>,
    first_failure: Option<Transition>,
    latest_state: Option<Transition>,
    flapping_count: usize,
    services: Vec<Service>,
}

fn canonical(at: &str) -> bool {
    at.len() == 24
        && at
            .parse::<DateTime<Utc>>()
            .is_ok_and(|t| t.to_rfc3339_opts(SecondsFormat::Millis, true) == at)
}

pub fn service(id: &str, bytes: &[u8]) -> Result<Service> {
    let name = id.strip_prefix('@').unwrap_or(id);
    ensure!(
        !name.is_empty()
            && id.len() <= 128
            && name != "."
            && name != ".."
            && name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-".contains(&c)),
        "unsupported health identity"
    );
    ensure!(bytes.len() <= 128 * 1024, "large health history");
    let mut history: History = serde_json::from_value(
        lasso_state::decode_bounded_json(bytes)
            .map_err(|_| anyhow::anyhow!("invalid health history"))?,
    )
    .map_err(|_| anyhow::anyhow!("invalid health fields"))?;
    let rows = &mut history.transitions;
    ensure!(
        history.service_id == id && canonical(&history.updated_at) && rows.len() <= 50,
        "invalid health source"
    );
    for event in rows.iter() {
        let reason = match event.status {
            Status::Healthy => "healthcheck_passed",
            Status::Unhealthy => "healthcheck_failed",
        };
        ensure!(
            event.service_id == id
                && canonical(&event.at)
                && event.reason == reason
                && matches!(
                    event.check_type.as_str(),
                    "process"
                        | "tcp"
                        | "udp"
                        | "http"
                        | "variable"
                        | "file"
                        | "aggregate"
                        | "provider"
                        | "unknown"
                ),
            "invalid health transition"
        );
    }
    // Canonical UTC timestamps sort chronologically. Stable ordering keeps
    // observations within one millisecond in their original sequence.
    rows.sort_by(|a, b| a.at.cmp(&b.at));
    let first_failure = rows.iter().find(|r| r.status == Status::Unhealthy).cloned();
    let flapping_count = rows
        .windows(2)
        .filter(|w| w[0].status != w[1].status)
        .count();
    Ok(Service {
        service_id: id.into(),
        transition_count: rows.len(),
        impacted: first_failure.is_some() || flapping_count > 0,
        first_failure,
        latest_state: rows.last().cloned(),
        flapping_count,
    })
}

// Reference collation for the accepted lowercase ASCII catalog alphabet.
fn order(id: &str) -> impl Iterator<Item = u8> + '_ {
    id.bytes().map(|c| match c {
        b'_' => 0,
        b'-' => 1,
        b'.' => 2,
        b'@' => 3,
        _ => c,
    })
}

pub fn summarize(mut services: Vec<Service>) -> Result<Summary> {
    ensure!(services.len() <= 256, "health scope too large");
    let mut ids = BTreeSet::new();
    ensure!(
        services.iter().all(|s| ids.insert(&s.service_id)),
        "duplicate health identity"
    );
    services.sort_by(|a, b| order(&a.service_id).cmp(order(&b.service_id)));
    let first_failure = services
        .iter()
        .filter_map(|s| s.first_failure.as_ref())
        .min_by_key(|e| &e.at)
        .cloned();
    // Like the reference stable descending sort, prefer the first service on a tie.
    let latest_state = services
        .iter()
        .filter_map(|s| s.latest_state.as_ref())
        .min_by_key(|e| std::cmp::Reverse(&e.at))
        .cloned();
    Ok(Summary {
        service_count: services.len(),
        impacted_service_ids: services
            .iter()
            .filter(|s| s.impacted)
            .map(|s| s.service_id.clone())
            .collect(),
        first_failure,
        latest_state,
        flapping_count: services.iter().map(|s| s.flapping_count).sum(),
        services,
    })
}
