//! Fixed metadata read, with no caller-controlled path or headers.
use super::{Client, Error, lifecycle::Operation};
use serde_json::{Value as V, json};
use std::collections::BTreeMap;

pub struct EventPage {
    path: String,
    filters: BTreeMap<String, String>,
    limit: u64,
    offset: u64,
}
fn numeric(s: &str) -> Option<u64> {
    if s.len() > 10 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}
fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:@+".contains(&b))
}
fn prefix(s: &str) -> bool {
    s.split('/').count() <= 2 && s.split('/').all(|p| label(p) && p != "." && p != "..")
}
fn hash(s: &str) -> bool {
    s.strip_prefix("sha256:")
        .is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}
const FIELDS: &[&str] = &[
    "serviceId",
    "providerId",
    "sourceId",
    "operation",
    "outcome",
    "severity",
    "family",
    "refPrefix",
    "refHash",
];
impl EventPage {
    pub(crate) fn endpoint(&self) -> &str {
        &self.path
    }
    pub fn time_range(&self) -> (Option<&str>, Option<&str>) {
        (
            self.filters.get("since").map(String::as_str),
            self.filters.get("until").map(String::as_str),
        )
    }
    pub fn new(filters: BTreeMap<String, String>) -> Option<Self> {
        let mut path = String::from("/v1/events");
        let mut limit = 50;
        let mut offset = 0;
        for (key, value) in &filters {
            if value.len() > 256 {
                return None;
            }
            match key.as_str() {
                "limit" => {
                    limit = numeric(value)?;
                    if !(1..=200).contains(&limit) {
                        return None;
                    }
                }
                "cursor" => {
                    offset = numeric(value)?;
                    if offset > 200 {
                        return None;
                    }
                }
                "refPrefix" if prefix(value) => (),
                "refHash" if hash(value) => (),
                "since" | "until" if label(value) => (),
                k if FIELDS[..7].contains(&k) && label(value) => (),
                _ => return None,
            }
            path.push(if path.contains('?') { '&' } else { '?' });
            path.push_str(key);
            path.push('=');
            // Values have a closed ASCII grammar. A literal plus cannot become space.
            path.push_str(&value.replace('+', "%2B"));
        }
        Some(Self {
            path,
            filters,
            limit,
            offset,
        })
    }
    fn valid(&self, v: &V) -> bool {
        let Some(obj) = v.as_object() else {
            return false;
        };
        if !obj.keys().all(|k| {
            matches!(
                k.as_str(),
                "serviceId"
                    | "apiVersion"
                    | "outcome"
                    | "generatedAt"
                    | "limit"
                    | "events"
                    | "nextCursor"
                    | "safety"
            )
        }) || v["serviceId"] != "@secretsbroker"
            || v["apiVersion"] != "secretsbroker.local/v1"
            || v["outcome"] != "ready"
            || !v["generatedAt"].as_str().is_some_and(label)
            || v["limit"].as_u64() != Some(self.limit)
            || v["safety"]
                != json!({"metadataOnly":true,"rawRefIncluded":false,"valueMaterialIncluded":false})
        {
            return false;
        }
        let Some(rows) = v["events"].as_array() else {
            return false;
        };
        let end = self.offset + rows.len() as u64;
        if rows.len() as u64 > self.limit
            || end > 200
            || obj.get("nextCursor").is_some_and(|next| {
                rows.len() as u64 != self.limit || end >= 200 || next != &V::String(end.to_string())
            })
        {
            return false;
        }
        rows.iter().all(|row| {
            let Some(items) = row.as_object() else {
                return false;
            };
            ["id", "ts", "family", "severity", "operation", "outcome"]
                .iter()
                .all(|k| items.contains_key(*k))
                && matches!(row["severity"].as_str(), Some("info" | "warning" | "error"))
                && items.iter().all(|(k, value)| {
                    let Some(s) = value.as_str() else {
                        return false;
                    };
                    match k.as_str() {
                        "refPrefix" => prefix(s),
                        "refHash" => hash(s),
                        "id" | "ts" | "policyId" | "keyId" | "requestId" => label(s),
                        name => FIELDS[..7].contains(&name) && label(s),
                    }
                })
                && self.filters.iter().all(|(k, value)| {
                    if k == "refPrefix" {
                        row[k].as_str().is_some_and(|s| s.starts_with(value))
                    } else {
                        !FIELDS.contains(&k.as_str()) || row[k] == value.as_str()
                    }
                })
        })
    }
}
impl Client {
    pub async fn events(&self, page: &EventPage) -> Result<V, Error> {
        let value = tokio::time::timeout(
            self.deadline,
            self.connect(Operation::Events(page), Vec::new()),
        )
        .await
        .map_err(|_| Error::Timeout)??;
        let header = self
            .header
            .to_str()
            .map_err(|_| Error::InvalidConfiguration)?;
        let token = header.strip_prefix("Bearer ").unwrap_or(header);
        if page.valid(&value) && !value.to_string().contains(token) {
            Ok(value)
        } else {
            Err(Error::InvalidResponse)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_envelope_metadata_filter_and_progress() {
        let page = EventPage::new(BTreeMap::from([
            ("serviceId".into(), "demo".into()),
            ("limit".into(), "1".into()),
            ("cursor".into(), "2".into()),
        ]))
        .unwrap();
        assert_eq!(
            page.endpoint(),
            "/v1/events?cursor=2&limit=1&serviceId=demo"
        );
        let good = json!({"serviceId":"@secretsbroker","apiVersion":"secretsbroker.local/v1","outcome":"ready","limit":1,"nextCursor":"3","generatedAt":"2026-01-01T00:00:00Z","safety":{"metadataOnly":true,"rawRefIncluded":false,"valueMaterialIncluded":false},"events":[{"id":"e","ts":"2026-01-01T00:00:00Z","family":"audit_recorded","severity":"info","operation":"read","outcome":"ready","serviceId":"demo"}]});
        assert!(page.valid(&good));
        for (path, value) in [
            ("/events/0/serviceId", json!("other")),
            ("/events/0/id", json!("a/b/c")),
            ("/events/0/severity", json!("other")),
            ("/limit", json!(2)),
            ("/nextCursor", json!("2")),
            ("/safety/rawRefIncluded", json!(true)),
            ("/events", json!([])),
        ] {
            let mut bad = good.clone();
            *bad.pointer_mut(path).unwrap() = value;
            assert!(!page.valid(&bad));
        }
        for key in ["token", "payload", "secretValue", "ref"] {
            let mut bad = good.clone();
            bad["events"][0][key] = json!("private");
            assert!(!page.valid(&bad));
        }
        for (key, value) in [
            ("limit", "201"),
            ("cursor", "-1"),
            ("serviceId", "x&limit=9"),
            ("refPrefix", "a/b/c"),
            ("refHash", "raw"),
            ("url", "host"),
        ] {
            assert!(EventPage::new(BTreeMap::from([(key.into(), value.into())])).is_none());
        }
    }
}
