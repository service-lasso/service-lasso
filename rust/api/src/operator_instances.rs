//! Projection of bounded, already-classified facts. Never a registry authority.
use anyhow::{Result, ensure};
use chrono::{Datelike, SecondsFormat, Timelike, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Status {
    Active,
    Stale,
    Unknown,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    instance_id: String,
    api_url: String,
    api_port: i64,
    started_at: String,
    heartbeat_at: String,
    status: Status,
}
fn valid_id(value: &str) -> bool {
    value.len() == 19
        && value.starts_with("sl_")
        && value.as_bytes()[3..]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
}
fn origin(record: &Record) -> Option<String> {
    let url = url::Url::parse(&record.api_url).ok()?;
    let local = match url.host()? {
        url::Host::Domain(name) => name == "localhost",
        url::Host::Ipv4(address) => address.is_loopback(),
        url::Host::Ipv6(address) => address == std::net::Ipv6Addr::LOCALHOST,
    };
    (local
        && matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none_or(str::is_empty)
        && url
            .port_or_known_default()
            .is_some_and(|port| i64::from(port) == record.api_port))
    .then(|| url.origin().ascii_serialization())
}
fn last_seen(value: &str) -> Result<Option<String>> {
    let trimmed =
        value.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}');
    if trimmed.is_empty() || matches!(trimmed, "not-a-date" | "invalid") {
        return Ok(None);
    }
    static ISO: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}[Tt][0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,9})?(?:[Zz]|[+-][0-9]{2}:[0-9]{2})$")
            .expect("fixed registry timestamp grammar")
    });
    ensure!(ISO.is_match(value), "unsupported registry heartbeat");
    let date = chrono::DateTime::parse_from_rfc3339(value)
        .map_err(|_| anyhow::anyhow!("unsupported registry heartbeat"))?;
    // JS Date.parse rejects leap seconds rather than treating them as next minute.
    if date.nanosecond() >= 1_000_000_000 {
        return Ok(None);
    }
    let date = date.with_timezone(&Utc);
    ensure!(
        (0..=9999).contains(&date.year()),
        "unsupported registry heartbeat"
    );
    Ok(Some(date.to_rfc3339_opts(SecondsFormat::Millis, true)))
}

/// Caller facts do not prove the canonical registry was read or classified.
/// Unsupported source/date grammar must remain unavailable at route integration.
pub fn project_classified(records: Vec<Value>) -> Result<Vec<Value>> {
    ensure!(records.len() <= 4096, "registry record limit");
    let mut groups: BTreeMap<String, Vec<Record>> = BTreeMap::new();
    for value in records {
        ensure!(value.is_object(), "unsupported registry facts");
        let Some(id) = value
            .get("instanceId")
            .and_then(Value::as_str)
            .filter(|s| valid_id(s))
        else {
            continue;
        };
        let id = id.to_owned();
        let record: Record = serde_json::from_value(value)
            .map_err(|_| anyhow::anyhow!("unsupported registry facts"))?;
        ensure!(
            record.api_url.len() <= 4096
                && record.started_at.len() <= 128
                && record.heartbeat_at.len() <= 128,
            "registry fact limit"
        );
        groups.entry(id).or_default().push(record);
    }
    let mut rows = Vec::new();
    for (id, records) in groups {
        let active = records
            .iter()
            .filter(|r| r.status == Status::Active)
            .count();
        let selected = records
            .iter()
            .filter(|r| active == 0 || r.status == Status::Active)
            .reduce(|latest, current| {
                if current
                    .started_at
                    .encode_utf16()
                    .cmp(latest.started_at.encode_utf16())
                    .is_gt()
                {
                    current
                } else {
                    latest
                }
            })
            .ok_or_else(|| anyhow::anyhow!("empty registry group"))?;
        ensure!(selected.instance_id == id, "registry identity mismatch");
        let ambiguous = active > 1;
        let status = if ambiguous {
            "unknown"
        } else {
            match selected.status {
                Status::Active => "active",
                Status::Stale => "stale",
                Status::Unknown => "unknown",
            }
        };
        rows.push(json!({"id":id,"name":format!("Service Lasso ({id})"),
            "baseUrl":if ambiguous { None } else { origin(selected) },"status":status,"lastSeen":last_seen(&selected.heartbeat_at)?}));
    }
    ensure!(
        serde_json::to_vec(&rows)?.len() <= 1024 * 1024,
        "instance projection limit"
    );
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn record() -> Value {
        json!({"instanceId":"sl_0123456789abcdef","apiUrl":"http://127.0.0.1:5050/private?token=PRIVATE#secret","apiPort":5050,"startedAt":"2026-12-27T00:00:00Z","heartbeatAt":"2026-12-27T01:00:00+01:00","status":"active","token":"PRIVATE","workspaceRoot":"PRIVATE"})
    }
    #[test]
    fn private_facts_only_produce_canonical_public_metadata() {
        let rows = project_classified(vec![record()]).unwrap();
        assert_eq!(rows[0]["baseUrl"], "http://127.0.0.1:5050");
        assert_eq!(rows[0]["lastSeen"], "2026-12-27T00:00:00.000Z");
        assert!(!serde_json::to_string(&rows).unwrap().contains("PRIVATE"));
    }
    #[test]
    fn duplicate_active_has_no_endpoint_and_invalid_ids_are_filtered() {
        let mut invalid = record();
        invalid["instanceId"] = json!("foreign");
        let rows = project_classified(vec![invalid, record(), record()]).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["status"], "unknown");
        assert!(rows[0]["baseUrl"].is_null());
    }
    #[test]
    fn active_precedence_ties_and_unsupported_dates_are_explicit() {
        let mut stale = record();
        stale["status"] = json!("stale");
        stale["startedAt"] = json!("z");
        assert_eq!(
            project_classified(vec![stale, record()]).unwrap()[0]["status"],
            "active"
        );
        let mut unsupported = record();
        unsupported["heartbeatAt"] = json!("2026-12-27");
        assert!(project_classified(vec![unsupported]).is_err());
        assert!(project_classified(vec![Value::Null]).is_err());
    }
}
