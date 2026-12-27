//! Authenticated REST lifecycle history. The owner supplies verified public events only.
use serde_json::{Value as V, json};
use std::collections::HashMap;

fn number(raw: &str) -> Option<f64> {
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = raw.to_ascii_lowercase().strip_prefix(prefix) {
            if digits.is_empty() {
                return None;
            }
            return digits.chars().try_fold(0., |n, c| {
                Some(n * f64::from(radix) + f64::from(c.to_digit(radix)?))
            });
        }
    }
    raw.parse::<f64>().ok().filter(|v| v.is_finite())
}

pub fn page(mut events: Vec<V>, target: &str) -> V {
    let mut fields = HashMap::new();
    for (name, value) in
        form_urlencoded::parse(target.split_once('?').map_or("", |v| v.1).as_bytes())
    {
        fields
            .entry(name.into_owned())
            .or_insert(value.into_owned());
    }
    let get = |key: &str| {
        fields
            .get(key)
            .map(|s| {
                s.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
            })
            .filter(|s| !s.is_empty())
    };
    let limit = get("limit")
        .and_then(number)
        .filter(|v| v.is_finite() && *v >= 1.)
        .unwrap_or(100.)
        .min(500.) as usize;
    let cursor = get("cursor")
        .and_then(number)
        .filter(|v| v.is_finite())
        .unwrap_or(0.) as usize;
    let needle = get("query").map(str::to_lowercase);
    let outcome = fields
        .get("outcome")
        .map(String::as_str)
        .filter(|v| matches!(*v, "success" | "failure"));
    let chain = if events.is_empty() {
        "unavailable"
    } else {
        "verified"
    };
    events.retain(|event| {
        let stamp = event["timestamp"].as_str().unwrap_or_default();
        if ["serviceId", "actor", "action", "source", "subjectType"]
            .iter()
            .any(|k| get(k).is_some_and(|v| event[*k] != v))
            || outcome.is_some_and(|v| event["outcome"] != v)
            || get("since").is_some_and(|v| stamp < v)
            || get("until").is_some_and(|v| stamp > v)
        {
            return false;
        }
        needle.as_ref().is_none_or(|q| {
            [
                "id",
                "source",
                "action",
                "actor",
                "subject",
                "serviceId",
                "method",
                "routeTemplate",
                "summary",
                "reason",
                "relatedRevisionId",
            ]
            .iter()
            .filter_map(|k| event[*k].as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
            .contains(q)
        })
    });
    events.sort_by(|a, b| {
        b["timestamp"]
            .as_str()
            .cmp(&a["timestamp"].as_str())
            .then_with(|| b["sequence"].as_u64().cmp(&a["sequence"].as_u64()))
    });
    let total = events.len();
    let page: Vec<_> = events.into_iter().skip(cursor).take(limit).collect();
    let end = cursor.saturating_add(page.len());
    let next = (end < total).then(|| end.to_string());
    json!({"events":page,"nextCursor":next,"source":"runtime-audit","chainStatus":chain,"rawMaterialReturned":false,"pagination":{"limit":limit,"total":total,"nextCursor":next}})
}
