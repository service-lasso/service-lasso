//! Reviewed-manifest registry projection and bounded, non-executable action plans.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanError {
    pub code: String,
    pub message: String,
}
pub type Result<T> = std::result::Result<T, PlanError>;
fn error(code: &str, message: &str) -> PlanError {
    PlanError {
        code: code.into(),
        message: message.into(),
    }
}
fn object<'a>(value: &'a Value, name: &str) -> Result<&'a Map<String, Value>> {
    value
        .as_object()
        .ok_or_else(|| error("invalid_workflow", name))
}
fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| error("invalid_workflow", key))
}
fn optional(out: &mut Value, source: &Value, keys: &[&str]) {
    for key in keys {
        if let Some(value) = source.get(*key) {
            out[*key] = value.clone();
        }
    }
}
fn canonical(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<_> = map.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            format!(
                "{{{}}}",
                keys.into_iter()
                    .map(|k| format!(
                        "{}:{}",
                        serde_json::to_string(k).unwrap(),
                        canonical(&map[k])
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        Value::Array(values) => format!(
            "[{}]",
            values.iter().map(canonical).collect::<Vec<_>>().join(",")
        ),
        Value::Number(n) => ryu_js::Buffer::new()
            .format(n.as_f64().unwrap())
            .to_string(),
        _ => value.to_string(),
    }
}
fn component(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
fn steps(service: &str, action_id: &str, action: &Value) -> Result<Vec<Value>> {
    let fallback = vec![json!({"id":action_id,"actionId":action_id})];
    let values = match action.get("steps") {
        None => &fallback,
        Some(Value::Array(v)) if v.is_empty() => &fallback,
        Some(Value::Array(v)) => v,
        _ => return Err(error("invalid_workflow", "steps must be an array")),
    };
    values.iter().map(|step| {
        let id = text(step,"id")?; let target = text(step,"actionId")?;
        let mut out = json!({"id":id,"type":"service-lasso-action","actionId":target,"endpoint":format!("/api/services/{}/actions/{}/runs",component(service),component(target))});
        optional(&mut out,step,&["run","condition","parameters"]); Ok(out)
    }).collect()
}
/// Projects reviewed discovery records. Time is injected so callers control clock provenance.
/// Does not discover files, execute commands, evaluate conditions or schedule work.
pub fn build_registry(services: &[Value], generated_at: &str) -> Result<Value> {
    let mut workflows = Vec::new();
    for service in services {
        let manifest = service
            .get("manifest")
            .ok_or_else(|| error("invalid_workflow", "manifest missing"))?;
        object(manifest, "manifest")?;
        if manifest.get("enabled") == Some(&Value::Bool(false)) {
            continue;
        }
        let service_id = text(manifest, "id")?;
        let actions = match manifest.get("actions") {
            None => continue,
            Some(v) => object(v, "actions")?,
        };
        for (action_id, action) in actions {
            object(action, "action")?;
            let schedules = match action.get("schedules") {
                None => continue,
                Some(v) => object(v, "schedules")?,
            };
            for (schedule_id, schedule) in schedules {
                object(schedule, "schedule")?;
                if schedule.get("enabled") == Some(&Value::Bool(false)) {
                    continue;
                }
                let mut entry = json!({"id":format!("{service_id}.{action_id}.{schedule_id}"),"managedBy":"service-lasso","registryVersion":1,"serviceId":service_id,"actionId":action_id,"scheduleId":schedule_id,"enabled":true,"tags":["service-lasso",format!("service:{service_id}"),format!("action:{action_id}")],"steps":steps(service_id,action_id,action)?,"source":{}});
                for (to, from) in [("serviceName", "name"), ("serviceVersion", "version")] {
                    if let Some(v) = manifest.get(from) {
                        entry[to] = v.clone();
                    }
                }
                if let Some(v) = action.get("label") {
                    entry["actionLabel"] = v.clone();
                }
                if let Some(v) = schedule.get("label") {
                    entry["scheduleLabel"] = v.clone();
                }
                text(schedule, "cron")?;
                optional(
                    &mut entry,
                    schedule,
                    &[
                        "cron",
                        "timezone",
                        "concurrencyPolicy",
                        "failurePolicy",
                        "parameters",
                    ],
                );
                optional(
                    &mut entry["source"],
                    service,
                    &["manifestPath", "serviceRoot"],
                );
                entry["checksum"] = json!(format!(
                    "{:x}",
                    Sha256::digest(canonical(&entry).as_bytes())
                ));
                workflows.push(entry);
            }
        }
    }
    // Node's default Intl locale in the supported reference runners is en-US.
    let collator =
        icu_collator::Collator::try_new(icu_locale::locale!("en-US").into(), Default::default())
            .map_err(|_| error("invalid_workflow", "collator initialization"))?;
    workflows
        .sort_by(|a, b| collator.compare(a["id"].as_str().unwrap(), b["id"].as_str().unwrap()));
    Ok(
        json!({"managedBy":"service-lasso","registryVersion":1,"generatedAt":generated_at,"workflows":workflows}),
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedAction {
    pub action_id: String,
    pub parameters: Value,
    pub steps: Vec<PlannedStep>,
    /// Always false: gateway policy and an explicitly supported executor are required.
    pub executable: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedStep {
    pub id: String,
    pub run: String,
    pub action: Box<PlannedAction>,
}
/// Planning accepts unconditional steps only. Unknown condition languages fail closed.
/// Policy (auth, confirmation, service state) and all execution remain with the gateway.
pub fn plan_action(service: &Value, action_id: &str, parameters: &Value) -> Result<PlannedAction> {
    let manifest = service
        .get("manifest")
        .ok_or_else(|| error("invalid_workflow", "manifest missing"))?;
    if manifest.get("enabled") == Some(&Value::Bool(false)) {
        return Err(error("disabled_service", "service disabled"));
    }
    let actions = object(&manifest["actions"], "actions")?;
    let mut path = HashSet::new();
    let mut count = 0;
    visit(actions, action_id, parameters, &mut path, &mut count, 0)
}
fn validate_schema(value: &Value, schema: &Value, depth: usize) -> Result<()> {
    if depth > 32 {
        return Err(error("workflow_limit", "schema depth exceeded"));
    }
    object(schema, "payload schema")?;
    if let Some(types) = schema.get("type") {
        let types = if types.is_array() {
            types.as_array().unwrap().clone()
        } else {
            vec![types.clone()]
        };
        let mut matches = false;
        for t in types {
            matches |= match t.as_str() {
                Some("null") => value.is_null(),
                Some("string") => value.is_string(),
                Some("boolean") => value.is_boolean(),
                Some("object") => value.is_object(),
                Some("array") => value.is_array(),
                Some("number") => value.is_number(),
                Some("integer") => value.as_f64().is_some_and(|v| v.fract() == 0.0),
                _ => return Err(error("invalid_action_payload", "unknown schema type")),
            };
        }
        if !matches {
            return Err(error("invalid_action_payload", "schema type mismatch"));
        }
    }
    if schema.get("properties").is_some()
        || schema.get("required").is_some()
        || schema.get("additionalProperties") == Some(&Value::Bool(false))
    {
        let values = object(value, "payload must be an object")?;
        if let Some(required) = schema.get("required") {
            for key in required
                .as_array()
                .ok_or_else(|| error("invalid_action_payload", "required must be array"))?
            {
                if !values.contains_key(
                    key.as_str()
                        .ok_or_else(|| error("invalid_action_payload", "invalid required key"))?,
                ) {
                    return Err(error(
                        "invalid_action_payload",
                        "required parameter missing",
                    ));
                }
            }
        }
        let empty = Map::new();
        let properties = match schema.get("properties") {
            None => &empty,
            Some(v) => object(v, "schema properties")?,
        };
        for (key, value) in values {
            if let Some(s) = properties.get(key) {
                validate_schema(value, s, depth + 1)?;
            } else if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
                return Err(error("invalid_action_payload", "additional parameter"));
            }
        }
    }
    Ok(())
}
fn visit(
    actions: &Map<String, Value>,
    id: &str,
    parameters: &Value,
    path: &mut HashSet<String>,
    count: &mut usize,
    depth: usize,
) -> Result<PlannedAction> {
    *count += 1;
    if depth > 32
        || *count > 256
        || serde_json::to_vec(parameters).map_or(true, |v| v.len() > 65536)
    {
        return Err(error("workflow_limit", "plan limits exceeded"));
    }
    object(parameters, "parameters must be an object")?;
    if !path.insert(id.into()) {
        return Err(error("workflow_cycle", "cyclic action reference"));
    }
    let action = actions
        .get(id)
        .ok_or_else(|| error("unknown_action", "action reference not found"))?;
    object(action, "action")?;
    if action.get("mode").is_some_and(|v| {
        !["command", "workflow", "built-in", "handler"]
            .iter()
            .any(|mode| v == mode)
    }) {
        return Err(error("unsupported_action", "unknown action mode"));
    }
    if let Some(schema) = action.get("payload").and_then(|v| v.get("schema")) {
        validate_schema(parameters, schema, 0)?;
    }
    let mut planned = Vec::new();
    if let Some(values) = action.get("steps") {
        let mut ids = HashSet::new();
        for step in values
            .as_array()
            .ok_or_else(|| error("invalid_workflow", "steps must be array"))?
        {
            let step_id = text(step, "id")?;
            if !ids.insert(step_id) {
                return Err(error("invalid_workflow", "duplicate step id"));
            }
            if step
                .get("type")
                .is_some_and(|v| v != "service-lasso-action")
            {
                return Err(error("unsupported_action", "unsupported step type"));
            }
            if step.get("condition").is_some() {
                return Err(error(
                    "unsupported_condition",
                    "condition evaluation is not supported",
                ));
            }
            let run = match step.get("run") {
                None => "on-success",
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| error("invalid_workflow", "invalid run policy"))?,
            };
            if !["always", "on-success"].contains(&run) {
                return Err(error("invalid_workflow", "invalid run policy"));
            }
            let target = text(step, "actionId")?;
            let empty = json!({});
            let params = step.get("parameters").unwrap_or(&empty);
            planned.push(PlannedStep {
                id: step_id.into(),
                run: run.into(),
                action: Box::new(visit(actions, target, params, path, count, depth + 1)?),
            });
        }
    }
    path.remove(id);
    Ok(PlannedAction {
        action_id: id.into(),
        parameters: parameters.clone(),
        steps: planned,
        executable: false,
    })
}
/// Explicit execution denial; a plan must never accidentally grant process authority.
pub fn execute(_plan: &PlannedAction) -> Result<()> {
    Err(error(
        "unsupported_action",
        "native workflow execution is not implemented",
    ))
}

pub mod automation;
pub mod calendar;
