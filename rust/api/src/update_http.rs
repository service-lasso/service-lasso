//! Read service release state from the supervisor snapshot only.
use super::{Decision, Query};
use serde_json::{Value as V, json};

fn segment(raw: &str) -> Option<String> {
    let mut bytes = raw.bytes();
    let mut id = Vec::new();
    while let Some(c) = bytes.next() {
        id.push(if c == b'%' {
            let a = char::from(bytes.next()?).to_digit(16)?;
            let b = char::from(bytes.next()?).to_digit(16)?;
            (a * 16 + b) as u8
        } else {
            c
        });
    }
    let id = String::from_utf8(id).ok()?;
    lasso_native::manifest::part(&id).ok()?;
    Some(id)
}

fn row(s: &V) -> Option<V> {
    let id = s["id"].as_str()?;
    let state = &s["update"];
    let updated = state["updatedAt"].as_str()?;
    chrono::DateTime::parse_from_rfc3339(updated).ok()?;
    let kind = state["state"].as_str()?;
    if !matches!(
        kind,
        "installed" | "failed" | "available" | "downloadedCandidate"
    ) {
        return None;
    }
    let failed = if kind == "failed" {
        json!({"reason":"Service update failed.","failedAt":state["failedAt"].as_str()?,"sourceStatus":null})
    } else {
        V::Null
    };
    let last = if state["lastCheck"].is_null() {
        V::Null
    } else {
        let check = &state["lastCheck"];
        let status = check["status"].as_str()?;
        let reason = match status {
            "latest" => "The installed selection is current.",
            "pinned" => "The service uses its pinned selection.",
            "update_available" => "A catalog candidate is available.",
            _ => return None,
        };
        json!({"checkedAt":check["checkedAt"].as_str()?,"status":status,"reason":reason,
          "sourceRepo":null,"track":null,"installedTag":null,"manifestTag":null,"latestTag":state["available"]["tag"]})
    };
    let available = if matches!(kind, "available" | "downloadedCandidate") {
        json!({"tag":state["available"]["tag"].as_str()?,"version":null,"releaseUrl":null,
          "publishedAt":null,"assetName":null,"assetUrl":null})
    } else {
        V::Null
    };
    // Never disclose acquisition URLs or host paths through the remote API.
    let candidate = if kind == "downloadedCandidate" {
        let staged = &state["downloadedCandidate"];
        if staged["tag"] != available["tag"] {
            return None;
        }
        json!({"tag":staged["tag"],"version":null,"assetName":null,"assetUrl":null,
          "archivePath":null,"extractedPath":null,"downloadedAt":staged["downloadedAt"].as_str()?})
    } else {
        V::Null
    };
    Some(
        json!({"serviceId":id,"update":{"serviceId":id,"state":kind,"updatedAt":updated,
      "lastCheck":last,"provenance":null,"available":available,"downloadedCandidate":candidate,
      "installDeferred":null,"failed":failed,"hookResults":[]}}),
    )
}
pub(super) fn read(q: &Query, path: &str) -> Option<Decision> {
    if path == "/api/updates" {
        let Some(mut rows) = q.services.iter().map(row).collect::<Option<Vec<_>>>() else {
            return Some(q.reject(503, "update_state_unavailable"));
        };
        rows.sort_by(|a, b| {
            lasso_engine_prototype::locale(
                a["serviceId"].as_str().unwrap(),
                b["serviceId"].as_str().unwrap(),
            )
        });
        return Some(q.response(200, json!({"action":"list","services":rows})));
    }
    let raw = path
        .strip_prefix("/api/services/")?
        .strip_suffix("/updates")?;
    let Some(id) = segment(raw) else {
        return Some(q.reject(400, "invalid_service_id"));
    };
    let Some(s) = q.services.iter().find(|s| s["id"] == id) else {
        return Some(q.reject(404, "unknown_service"));
    };
    Some(match row(s) {
        Some(value) => q.response(200, value),
        None => q.reject(503, "update_state_unavailable"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_staged_identity_without_local_paths() {
        let at = "2026-12-23T00:00:00.000Z";
        let mut input = json!({"id":"fixture","update":{"state":"downloadedCandidate","updatedAt":at,
            "lastCheck":{"checkedAt":at,"status":"update_available"},"available":{"tag":"v2"},
            "downloadedCandidate":{"tag":"v2","downloadedAt":at,"archivePath":"private","assetUrl":"private"}}});
        let public = row(&input).unwrap();
        assert_eq!(public["update"]["downloadedCandidate"]["tag"], "v2");
        assert!(!public.to_string().contains("private"));
        input["update"]["downloadedCandidate"]["tag"] = json!("wrong");
        assert!(row(&input).is_none());
        input["update"] = V::Null;
        assert!(row(&input).is_none());
    }
}
