//! Closed restart-bound Doctor routes and public policy source. Original bodies stay native.
use crate::{Decision, Query, Role};
use lasso_native::runtime::{RestartDoctorResult, Runtime};
use serde_json::{Value as V, json};
pub const ACTION: &str = "service_restart";
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Preview,
    Execute,
    Read,
    Cancel,
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Preview => "preview",
            Self::Execute => "execute",
            Self::Read => "read",
            Self::Cancel => "cancel",
        }
    }
}
fn opaque(value: &str, prefix: &str) -> bool {
    value
        .strip_prefix(prefix)
        .is_some_and(|tail| tail.len() == 32 && tail.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
}
pub fn endpoint(method: &str, target: &str) -> Option<(String, Kind)> {
    if target.contains('?') {
        return None;
    }
    let tail = target.strip_prefix("/api/operator/v2/")?;
    if let Some(operation) = tail.strip_prefix("operations/") {
        let original = operation;
        let (operation, verb) = operation.split_once('/').unwrap_or((operation, "read"));
        if !opaque(operation, "restart-doctor-operation-") {
            return None;
        }
        return match (method, verb) {
            ("GET", "read") if original == operation => Some((operation.into(), Kind::Read)),
            ("POST", "cancel") => Some((operation.into(), Kind::Cancel)),
            _ => None,
        };
    }
    let (service, verb) = tail.strip_prefix("services/")?.split_once('/')?;
    let service = service.replace("%40", "@");
    if !id(&service) || method != "POST" {
        return None;
    }
    match verb {
        "preview" => Some((service, Kind::Preview)),
        "execute" => Some((service, Kind::Execute)),
        _ => None,
    }
}
pub fn select(method: &str, target: &str, body: &V) -> Option<(String, Kind)> {
    let (id, kind) = endpoint(method, target)?;
    let claimed = match kind {
        Kind::Preview => body["actionId"] == ACTION,
        Kind::Execute => {
            body["planId"]
                .as_str()
                .is_some_and(|s| s.starts_with("restart-doctor-plan-"))
                || body["confirmationId"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("restart-doctor-confirm-"))
                || body["confirmationResponse"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("confirm service-restart "))
        }
        _ => true,
    };
    claimed.then_some((id, kind))
}
pub fn claimed(target: &str, body: &V) -> bool {
    target
        .split('?')
        .next()
        .unwrap_or_default()
        .starts_with("/api/operator/v2/operations/restart-doctor-operation-")
        || body["actionId"] == ACTION
        || body["planId"]
            .as_str()
            .is_some_and(|s| s.starts_with("restart-doctor-plan-"))
        || body["confirmationId"]
            .as_str()
            .is_some_and(|s| s.starts_with("restart-doctor-confirm-"))
        || body["confirmationResponse"]
            .as_str()
            .is_some_and(|s| s.starts_with("confirm service-restart "))
}
pub fn request_shape(method: &str, target: &str, body: &V) -> V {
    select(method, target, body).map_or_else(
        || json!({"kind":"invalid","valid":false}),
        |(_, kind)| shape(body, kind),
    )
}
pub fn valid_body(body: &V, kind: Kind) -> bool {
    if kind == Kind::Read {
        return body.is_null() || body == &json!({});
    }
    if kind == Kind::Preview && body.get("input").is_some() {
        if body["input"] != json!({}) {
            return false;
        }
        let mut without = body.clone();
        without.as_object_mut().unwrap().remove("input");
        return valid_body(&without, kind);
    }
    let keys: &[&str] = match kind {
        Kind::Preview => &["actionId", "definitionRevision", "expectedRevision"],
        Kind::Execute => &[
            "planId",
            "expectedRevision",
            "idempotencyKey",
            "confirmationId",
            "confirmationResponse",
        ],
        Kind::Cancel => &[],
        Kind::Read => unreachable!(),
    };
    body.as_object().is_some_and(|object| {
        object.len() == keys.len()
            && keys.iter().all(|key| {
                object
                    .get(*key)
                    .is_some_and(|v| v.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 200))
            })
            && (kind != Kind::Preview || body["actionId"] == ACTION)
    })
}
pub fn shape(body: &V, kind: Kind) -> V {
    json!({"kind":kind.name(),"valid":valid_body(body,kind)})
}
pub fn capture(runtime: &mut Runtime, q: &Query, id: &str, kind: Kind) -> V {
    let mut source = json!({"id":id,"definitionRevision":q.digest,"generation":q.revision.to_string(),"modelEpoch":q.epoch.to_string()});
    if kind == Kind::Preview && q.role == Role::Admin {
        let binding = runtime.restart_doctor_binding(id).ok();
        source["commitment"] = json!(binding);
        source["available"] = json!(binding.is_some());
    }
    source
}
pub fn decide(q: &Query) -> Option<Decision> {
    q.body.get("restartDoctorRequest")?;
    if q.role == Role::Anonymous {
        return Some(q.reject(401, "authentication_required"));
    }
    if q.role != Role::Admin {
        return Some(q.reject(403, "permission_denied"));
    }
    let Some((id, kind)) = endpoint(&q.method, &q.target) else {
        return Some(q.reject(400, "invalid_request"));
    };
    let generation = q.revision.to_string();
    let epoch = q.epoch.to_string();
    Some(
        if q.body["restartDoctorRequest"]["kind"] != kind.name()
            || q.body["restartDoctorRequest"]["valid"] != true
        {
            q.reject(400, "invalid_request")
        } else if matches!(kind, Kind::Preview | Kind::Execute)
            && !q.services.iter().any(|service| service["id"] == id)
        {
            q.reject(404, "unknown_service")
        } else if q.body["restartDoctorSource"]["id"] != id
            || q.body["restartDoctorSource"]["definitionRevision"] != q.digest
            || q.body["restartDoctorSource"]["generation"].as_str() != Some(generation.as_str())
            || q.body["restartDoctorSource"]["modelEpoch"].as_str() != Some(epoch.as_str())
        {
            q.reject(503, "source_unavailable")
        } else if kind == Kind::Preview && q.body["restartDoctorSource"]["available"] != true {
            q.reject(422, "dependency_blocked")
        } else {
            q.response(200, json!({"restartDoctorRoute":kind.name(),"id":id}))
        },
    )
}
pub fn operation(record: &RestartDoctorResult) -> anyhow::Result<V> {
    let (status, phase, active) = match record.status.as_str() {
        "running" => ("running", "executing", true),
        "succeeded" => ("succeeded", "completed", false),
        "failed" => ("failed", "failed", false),
        "cancelled" => ("cancelled", "cancelled", false),
        "unknown_after_crash" => ("unknown_after_crash", "unknown_after_crash", false),
        _ => anyhow::bail!("restart operation source unavailable"),
    };
    let correlation = record
        .operation_id
        .strip_prefix("restart-doctor-operation-")
        .ok_or_else(|| anyhow::anyhow!("restart correlation unavailable"))?;
    Ok(
        json!({"operationId":record.operation_id,"actionId":ACTION,"serviceId":record.service_id,"targets":[record.service_id],"status":status,"phase":phase,"outcome":if active{V::Null}else{json!(status)},"correlationId":correlation,"createdAt":record.created_at,"updatedAt":record.updated_at,"expiresAt":record.expires_at,"cancellationSupported":false}),
    )
}
