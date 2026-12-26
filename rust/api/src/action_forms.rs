//! Public operator forms use an explicit whitelist. Commands, launch arguments,
//! private payload declarations and executable paths have no representation.
use crate::operator::available;
use serde_json::{Value as V, json};
pub fn name_ok(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
fn description(text: &str) -> Result<&str, &'static str> {
    if text.len() > 1024
        || text
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err("source_corrupt");
    }
    let lower = text.to_ascii_lowercase();
    if text.contains(['/', '\\'])
        || [
            "password",
            "bearer ",
            "secret",
            "token=",
            "-----begin",
            "credential",
        ]
        .iter()
        .any(|s| lower.contains(s))
    {
        return Err("source_corrupt");
    }
    Ok(text)
}
pub fn build(
    manifest: &V,
    revision: &str,
    setup: bool,
    mut grant: impl FnMut(&str) -> V,
) -> Result<V, &'static str> {
    let mut data = json!({"serviceId":manifest["id"],"definitionRevision":revision,"availability":available()});
    let key = if setup { "steps" } else { "actions" };
    let entries = if setup {
        manifest["setup"].get("steps")
    } else {
        manifest.get("actions")
    };
    let mut rows = Vec::new();
    if let Some(entries) = entries {
        let entries = entries.as_object().ok_or("source_corrupt")?;
        if entries.len() > 128 {
            return Err("limit_exceeded");
        }
        for (id, entry) in entries {
            if !name_ok(id) || !entry.is_object() {
                return Err("source_corrupt");
            }
            let text = entry
                .get("description")
                .or_else(|| if setup { None } else { entry.get("label") });
            let desc = description(match text {
                Some(v) => v.as_str().ok_or("source_corrupt")?,
                None => id,
            })?;
            let availability = grant(id);
            let expected = (availability["available"] == true).then_some(revision);
            let row = if setup {
                let rerun = entry
                    .get("rerun")
                    .map_or(Some("manual"), V::as_str)
                    .filter(|s| matches!(*s, "manual" | "always" | "ifMissing"))
                    .ok_or("source_corrupt")?;
                json!({"stepId":id,"description":desc,"rerun":rerun,"definitionRevision":revision,"inputFields":[],"status":null,"availability":availability,"expectedRevision":expected})
            } else {
                let permission = match entry.get("permissions") {
                    None => "service:read",
                    Some(value) => match value.as_array().ok_or("source_corrupt")?.first() {
                        None => "service:read",
                        Some(v) => v
                            .as_str()
                            .filter(|s| {
                                !s.is_empty()
                                    && s.len() <= 128
                                    && s.bytes()
                                        .all(|b| b.is_ascii_alphanumeric() || b":._-".contains(&b))
                            })
                            .ok_or("source_corrupt")?,
                    },
                };
                let scopes = if availability["supported"] == true {
                    json!(["service-lasso:lifecycle:write"])
                } else {
                    json!([])
                };
                json!({"actionId":id,"description":desc,"definitionRevision":revision,"payloadPolicy":{"inline":false,"references":false,"allowMixed":false,"required":false},"inputFields":null,"payloadReferences":[],"requiredProfile":"operator","requiredScopes":scopes,"declaredPermission":permission,"availability":availability,"expectedRevision":expected})
            };
            rows.push(row);
        }
    }
    data[key] = V::Array(rows);
    Ok(data)
}

pub fn selection(action: &str, input: &V) -> Option<String> {
    let fields = input.as_object()?;
    let id = match action {
        "setup_step_run"
            if fields.len() == 4
                && input["values"] == json!({})
                && input["includeManual"] == false
                && input["force"] == false =>
        {
            &input["stepId"]
        }
        "declared_action_run" if fields.len() == 1 => &input["declaredActionId"],
        _ => return None,
    };
    id.as_str().filter(|s| name_ok(s)).map(str::to_owned)
}
