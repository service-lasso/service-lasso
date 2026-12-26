//! Action declarations only, not request admission or scheduling authority.
use super::{
    LIMIT,
    artifact::{entries, ordered},
    execution,
    json_metadata::JsonMetadata,
    policies, required, trim,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Map, Value};
#[derive(Serialize)]
pub struct ActionMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    actions: Option<JsonMetadata>,
}
fn object(v: &Value) -> Result<()> {
    ensure!(v.is_object(), "action object required");
    Ok(())
}
fn insert(out: &mut Map<String, Value>, key: &str, v: Option<Value>) {
    if let Some(v) = v {
        out.insert(key.into(), v);
    }
}
fn text(v: Option<&Value>) -> Option<Value> {
    v.and_then(Value::as_str)
        .map(|s| Value::String(trim(s).into()))
}
fn required_text(v: Option<&Value>) -> Result<Value> {
    Ok(Value::String(
        required(v.context("action text required")?)?.into(),
    ))
}
fn enumeration(v: Option<&Value>, allowed: &[&str]) -> Result<Option<Value>> {
    v.map(|v| {
        let s = v.as_str().context("action enum required")?;
        ensure!(allowed.contains(&s), "action enum required");
        Ok(v.clone())
    })
    .transpose()
}
fn boolean(v: Option<&Value>) -> Result<Option<Value>> {
    Ok(policies::boolean(v)?.map(Value::Bool))
}
fn strings(v: Option<&Value>) -> Result<Option<Value>> {
    v.map(|v| {
        v.as_array()
            .context("action string array required")?
            .iter()
            .map(|v| {
                Ok(Value::String(
                    trim(v.as_str().context("action text required")?).into(),
                ))
            })
            .collect::<Result<Vec<_>>>()
            .map(Value::Array)
    })
    .transpose()
}
fn parameters(v: Option<&Value>) -> Result<Option<Value>> {
    v.map(|v| {
        object(v)?;
        Ok(v.clone())
    })
    .transpose()
}
fn schema(v: &Value) -> Result<Value> {
    object(v)?;
    let mut out = Map::new();
    if let Some(kind) = v.get("type") {
        let options = &[
            "string", "number", "integer", "boolean", "object", "array", "null",
        ];
        if let Some(a) = kind.as_array() {
            for v in a {
                enumeration(Some(v), options)?;
            }
        } else {
            enumeration(Some(kind), options)?;
        }
        out.insert("type".into(), kind.clone());
    }
    insert(&mut out, "required", strings(v.get("required"))?);
    let properties = v
        .get("properties")
        .map(|v| {
            let map = v.as_object().context("schema properties required")?;
            let mut out = Map::new();
            for (key, v) in entries(map) {
                out.insert(trim(key).into(), schema(v)?);
            }
            Ok::<_, anyhow::Error>(Value::Object(ordered(out)))
        })
        .transpose()?;
    insert(&mut out, "properties", properties);
    insert(
        &mut out,
        "additionalProperties",
        boolean(v.get("additionalProperties"))?,
    );
    Ok(Value::Object(out))
}
fn payload(v: &Value) -> Result<Value> {
    object(v)?;
    let mut out = Map::new();
    for key in ["inline", "references", "allowMixed", "required"] {
        insert(&mut out, key, boolean(v.get(key))?);
    }
    insert(&mut out, "schema", v.get("schema").map(schema).transpose()?);
    insert(
        &mut out,
        "recordInlineFields",
        strings(v.get("recordInlineFields"))?,
    );
    Ok(Value::Object(out))
}
fn cron(v: Option<&Value>) -> Result<Value> {
    let value = required_text(v)?;
    let s = value.as_str().unwrap();
    let count = s
        .split(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}')
        .filter(|s| !s.is_empty())
        .count();
    ensure!(count == 5 || count == 6, "five or six cron fields required");
    Ok(value)
}
fn schedules(v: &Value) -> Result<Value> {
    let map = v.as_object().context("action schedules object required")?;
    let mut out = Map::new();
    for (key, v) in entries(map) {
        let key = trim(key);
        ensure!(!key.is_empty(), "schedule identity required");
        object(v)?;
        ensure!(
            v.get("action").is_none() && v.get("actionId").is_none(),
            "attached schedule excludes action references"
        );
        let mut item = Map::new();
        insert(&mut item, "label", text(v.get("label")));
        insert(&mut item, "enabled", boolean(v.get("enabled"))?);
        item.insert("cron".into(), cron(v.get("cron"))?);
        insert(&mut item, "timezone", text(v.get("timezone")));
        insert(
            &mut item,
            "concurrencyPolicy",
            enumeration(
                v.get("concurrencyPolicy"),
                &["skip-if-running", "allow-parallel"],
            )?,
        );
        insert(
            &mut item,
            "failurePolicy",
            enumeration(
                v.get("failurePolicy"),
                &["record", "retry", "disable-schedule"],
            )?,
        );
        insert(&mut item, "parameters", parameters(v.get("parameters"))?);
        out.insert(key.into(), Value::Object(item));
    }
    Ok(Value::Object(ordered(out)))
}
fn steps(v: &Value) -> Result<Value> {
    let a = v.as_array().context("workflow steps required")?;
    a.iter()
        .map(|v| {
            object(v)?;
            enumeration(v.get("type"), &["service-lasso-action"])?;
            let mut out = Map::new();
            out.insert("id".into(), required_text(v.get("id"))?);
            out.insert("type".into(), Value::String("service-lasso-action".into()));
            out.insert("actionId".into(), required_text(v.get("actionId"))?);
            insert(
                &mut out,
                "run",
                enumeration(v.get("run"), &["always", "on-success"])?,
            );
            insert(&mut out, "condition", text(v.get("condition")));
            insert(&mut out, "parameters", parameters(v.get("parameters"))?);
            Ok(Value::Object(out))
        })
        .collect::<Result<Vec<_>>>()
        .map(Value::Array)
}
fn action(v: &Value) -> Result<Value> {
    object(v)?;
    let mut out = Map::new();
    let commandline = execution::mapping(v.get("commandline"), false)?;
    let command = v
        .get("command")
        .map(|v| required_text(Some(v)))
        .transpose()?;
    ensure!(
        v.get("mode").and_then(Value::as_str) != Some("command")
            || command.is_some()
            || commandline.is_some(),
        "command backing required"
    );
    insert(&mut out, "label", text(v.get("label")));
    insert(&mut out, "description", text(v.get("description")));
    insert(
        &mut out,
        "mode",
        enumeration(
            v.get("mode"),
            &["built-in", "command", "workflow", "handler"],
        )?,
    );
    insert(&mut out, "command", command);
    insert(&mut out, "commandline", commandline.map(Value::Object));
    insert(&mut out, "args", strings(v.get("args"))?);
    insert(&mut out, "cwd", text(v.get("cwd")));
    insert(
        &mut out,
        "env",
        execution::mapping(v.get("env"), true)?.map(Value::Object),
    );
    policies::whole(v.get("timeoutSeconds"), 1)?;
    insert(&mut out, "timeoutSeconds", v.get("timeoutSeconds").cloned());
    insert(
        &mut out,
        "requiredState",
        enumeration(v.get("requiredState"), &["any", "running", "stopped"])?,
    );
    for key in ["requiresConfirmation", "manualOnly"] {
        insert(&mut out, key, boolean(v.get(key))?);
    }
    insert(&mut out, "permissions", strings(v.get("permissions"))?);
    insert(&mut out, "steps", v.get("steps").map(steps).transpose()?);
    insert(
        &mut out,
        "payload",
        v.get("payload").map(payload).transpose()?,
    );
    insert(
        &mut out,
        "schedules",
        v.get("schedules").map(schedules).transpose()?,
    );
    Ok(Value::Object(out))
}
/// Partial action metadata. No executable or scheduling owner accepts this type.
pub fn actions(v: &Value) -> Result<ActionMetadata> {
    object(v)?;
    ensure!(serde_json::to_vec(v)?.len() <= LIMIT, "action input limit");
    let actions = v
        .get("actions")
        .map(|v| {
            let map = v.as_object().context("actions object required")?;
            let mut out = Map::new();
            for (key, v) in entries(map) {
                let key = trim(key);
                ensure!(!key.is_empty(), "action identity required");
                out.insert(key.into(), action(v)?);
            }
            Ok::<_, anyhow::Error>(JsonMetadata(Value::Object(ordered(out))))
        })
        .transpose()?;
    let out = ActionMetadata { actions };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "action output limit"
    );
    Ok(out)
}
