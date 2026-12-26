//! Existing confirmed shutdown route. The supervisor supplies only a bound intent.
use crate::{Decision, Query, Role};
use serde_json::{Value as V, json};
pub const ROUTE: &str = "/api/runtime/actions/shutdown";
pub fn route(method: &str, target: &str) -> bool {
    method == "POST" && target == ROUTE
}
pub fn project(role: Role, body: &V, current: Option<&lasso_state::NativeInstance>) -> V {
    if role != Role::Admin {
        return json!({"shutdownDenied":"permission_denied"});
    }
    let Some(current) = current else {
        return json!({"shutdownDenied":"binding_unavailable"});
    };
    if body.as_object().is_none_or(|v| v.len() != 4)
        || body["confirm"] != true
        || body["instanceId"] != current.instance_id
        || body["workspaceId"] != current.workspace_id
        || body["servicesId"] != current.services_id
    {
        return json!({"shutdownDenied":"confirmation_required"});
    }
    json!({"shutdownBinding":current.instance_id})
}
pub fn authorize(q: &Query) -> Decision {
    let (status, result) = if q.role != Role::Admin {
        (403, json!({"error":"permission_denied"}))
    } else if q.body.as_object().is_some_and(|v| v.len() == 1)
        && q.body["shutdownBinding"].as_str().is_some_and(|s| {
            s.strip_prefix("native-owner-").is_some_and(|s| {
                s.len() == 32
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        })
    {
        (200, json!({"nativeShutdown":true}))
    } else {
        (409, json!({"error":"confirmation_required"}))
    };
    Decision {
        epoch: q.epoch,
        revision: q.revision,
        request_id: q.request_id.clone(),
        status,
        result,
        effect: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_current_confirmed_admin_intent_reaches_policy() {
        let record = lasso_state::NativeInstance {
            schema_version: 1,
            artifact_tag: None,
            workspace_id: "a".repeat(64),
            services_id: "b".repeat(64),
            instance_id: format!("native-owner-{}", "c".repeat(32)),
            api: "http://127.0.0.1:12345".into(),
        };
        let valid = json!({"confirm":true,"instanceId":record.instance_id,"workspaceId":record.workspace_id,"servicesId":record.services_id});
        let query = |role, body| Query {
            epoch: 1,
            revision: 1,
            request_id: "unit".into(),
            role,
            method: "POST".into(),
            target: ROUTE.into(),
            body,
            services: vec![],
            audit: vec![],
            digest: "catalog".into(),
            binding: "owner".into(),
        };
        assert_eq!(
            authorize(&query(
                Role::Admin,
                project(Role::Admin, &valid, Some(&record))
            ))
            .status,
            200
        );
        assert_ne!(authorize(&query(Role::Admin, valid.clone())).status, 200);
        for role in [
            Role::Observer,
            Role::Anonymous,
            Role::Lifecycle,
            Role::RuntimeAdmin,
        ] {
            assert_ne!(
                authorize(&query(role, project(role, &valid, Some(&record)))).status,
                200
            );
        }
        for field in ["instanceId", "workspaceId", "servicesId", "confirm"] {
            let mut changed = valid.clone();
            changed[field] = V::Null;
            assert_ne!(
                authorize(&query(
                    Role::Admin,
                    project(Role::Admin, &changed, Some(&record))
                ))
                .status,
                200
            );
        }
    }
}
