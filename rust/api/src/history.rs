//! Read-only projections of the supervisor's service history.
use super::Query;
use serde_json::{Value as V, json};
const INVALID: &str = "invalid_request";
pub fn project(q: &Query, args: &V, result: &mut V, recovery: bool) -> Result<(), &'static str> {
    let obj = args.as_object().ok_or(INVALID)?;
    if obj
        .keys()
        .any(|k| !matches!(k.as_str(), "cursor" | "limit" | "serviceId"))
    {
        return Err(INVALID);
    }
    let limit = match obj.get("limit") {
        Some(n) => n
            .as_u64()
            .filter(|n| (1..=100).contains(n))
            .ok_or(INVALID)? as usize,
        None => {
            if recovery {
                20
            } else {
                50
            }
        }
    };
    let cursor = match obj.get("cursor") {
        Some(v) => v
            .as_str()
            .and_then(|s| s.parse::<usize>().ok().filter(|n| n.to_string() == s))
            .ok_or("invalid_cursor")?,
        None => 0,
    };
    let selected = match obj.get("serviceId") {
        Some(id) => Some(
            q.services
                .iter()
                .find(|s| s["id"] == *id)
                .ok_or("unknown_service")?,
        ),
        None => None,
    };
    let entries = if recovery {
        let service = selected.ok_or(INVALID)?;
        let events = service["recovery"].as_array().ok_or("source_unavailable")?;
        result["serviceId"] = service["id"].clone();
        result["updatedAt"] = events
            .first()
            .map(|e| e["at"].clone())
            .unwrap_or_else(|| result["generatedAt"].clone());
        result["safety"]["omittedSensitiveFields"] = json!([
            "hook and doctor commands",
            "stdout and stderr",
            "paths",
            "raw recovery messages"
        ]);
        events.clone()
    } else {
        let mut rows = vec![];
        for s in q
            .services
            .iter()
            .filter(|s| selected.is_none_or(|item| item["id"] == s["id"]))
        {
            let mut row = s.get("update").ok_or("source_unavailable")?.clone();
            row["serviceId"] = s["id"].clone();
            row["installed"] = s["lifecycle"]["installed"].clone();
            row["declaredVersion"] = s["version"].clone();
            rows.push(row);
        }
        rows.sort_by(|a, b| {
            lasso_engine_prototype::locale(
                a["serviceId"].as_str().unwrap_or_default(),
                b["serviceId"].as_str().unwrap_or_default(),
            )
        });
        result["safety"]["omittedSensitiveFields"] = json!([
            "release and asset URLs",
            "source repository configuration",
            "archive and extraction paths",
            "hook commands, stdout, and stderr",
            "raw failure and deferral reasons"
        ]);
        rows
    };
    let total = entries.len();
    if cursor > total {
        return Err("invalid_cursor");
    }
    let end = (cursor + limit).min(total);
    result[if recovery { "events" } else { "services" }] = json!(&entries[cursor..end]);
    result["pagination"] =
        json!({"total":total,"limit":limit,"nextCursor":(end<total).then(||end.to_string())});
    Ok(())
}
