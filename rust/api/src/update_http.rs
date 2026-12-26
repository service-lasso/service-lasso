//! Read service release state from the supervisor snapshot only.
use super::{Decision, Query, Role};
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

pub fn row(s: &V) -> Option<V> {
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
/// Recognize the complete mutation surface before decoding any selector.
pub fn mutation(q: &Query) -> Option<(&str, Option<String>)> {
    if q.method != "POST" {
        return None;
    }
    let path = q.target.split('?').next()?;
    if path == "/api/updates/check" {
        return Some(("check", None));
    }
    let tail = path.strip_prefix("/api/services/")?;
    for action in ["download", "install"] {
        if let Some(raw) = tail.strip_suffix(&format!("/update/{action}")) {
            return Some((action, segment(raw)));
        }
    }
    None
}
pub fn authorize(q: &Query) -> Option<Decision> {
    let (action, id) = mutation(q)?;
    Some(if q.role != Role::Admin {
        q.reject(403, "permission_denied")
    } else if action != "check" && id.is_none() {
        q.reject(400, "invalid_service_id")
    } else if !q.body.is_object()
        || q.body.as_object().unwrap().keys().any(|key| match action {
            "check" => key != "serviceId",
            "install" => !matches!(key.as_str(), "confirm" | "force"),
            _ => true,
        })
        || (action == "check"
            && q.body.get("serviceId").is_some_and(|v| {
                v.as_str()
                    .is_none_or(|s| lasso_native::manifest::part(s).is_err())
            }))
        || (action == "install"
            && ["force", "confirm"]
                .iter()
                .any(|key| q.body.get(key).is_some_and(|v| !v.is_boolean())))
    {
        q.reject(400, "invalid_body")
    } else if action == "install" && q.body["confirm"] != true {
        q.reject(409, "confirmation_required")
    } else if action == "install" && q.body["force"] == true {
        q.reject(409, "force_unavailable")
    } else {
        q.response(200, json!({"updateRoute":action,"id":id}))
    })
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
