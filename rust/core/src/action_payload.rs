//! Payload validation is separate from params and executable selection.
//! A reference value must already have been read under the supervisor's custody.
use anyhow::{Result, bail, ensure};
use serde_json::{Map, Value, json};

const LIMIT: usize = 65_536;
pub struct Payload {
    pub value: Value,
    pub metadata: Value,
}
fn depth(value: &Value, level: usize) -> Result<()> {
    ensure!(level <= 16, "action_payload_too_deep");
    match value {
        Value::Array(items) => {
            for item in items {
                depth(item, level + 1)?;
            }
        }
        Value::Object(items) => {
            for item in items.values() {
                depth(item, level + 1)?;
            }
        }
        _ => (),
    }
    Ok(())
}
fn validate_rule(rule: &Value, level: usize) -> Result<()> {
    ensure!(level <= 16, "invalid_action_payload_schema");
    let rules = rule
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("invalid_action_payload_schema"))?;
    ensure!(
        rules.keys().all(|k| matches!(
            k.as_str(),
            "type" | "properties" | "required" | "additionalProperties"
        )),
        "unsupported_action_payload_schema"
    );
    if let Some(types) = rules.get("type") {
        let known = |v: &Value| {
            v.as_str().is_some_and(|s| {
                matches!(
                    s,
                    "null" | "object" | "array" | "string" | "boolean" | "integer" | "number"
                )
            })
        };
        ensure!(
            known(types)
                || types
                    .as_array()
                    .is_some_and(|a| !a.is_empty() && a.len() <= 7 && a.iter().all(known)),
            "invalid_action_payload_schema"
        );
    }
    if let Some(p) = rules.get("properties") {
        let p = p
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("invalid_action_payload_schema"))?;
        ensure!(p.len() <= 128, "invalid_action_payload_schema");
        for rule in p.values() {
            validate_rule(rule, level + 1)?;
        }
    }
    if let Some(r) = rules.get("required") {
        ensure!(
            r.as_array()
                .is_some_and(|a| a.len() <= 128 && a.iter().all(|v| v.is_string())),
            "invalid_action_payload_schema"
        );
    }
    if let Some(a) = rules.get("additionalProperties") {
        ensure!(a.is_boolean(), "unsupported_action_payload_schema");
    }
    Ok(())
}
fn validate_policy(policy: &Value) -> Result<&Map<String, Value>> {
    let p = bounded_object(policy)?;
    ensure!(
        p.keys().all(|k| matches!(
            k.as_str(),
            "required" | "inline" | "references" | "allowMixed" | "schema" | "recordInlineFields"
        )),
        "unsupported_action_payload_policy"
    );
    for key in ["required", "inline", "references", "allowMixed"] {
        if let Some(v) = p.get(key) {
            ensure!(v.is_boolean(), "invalid_action_payload_policy");
        }
    }
    if let Some(fields) = p.get("recordInlineFields") {
        ensure!(
            fields
                .as_array()
                .is_some_and(|a| a.len() <= 128 && a.iter().all(Value::is_string)),
            "invalid_action_payload_policy"
        );
    }
    if let Some(rule) = p.get("schema") {
        validate_rule(rule, 0)?;
    }
    Ok(p)
}
fn bounded_object(value: &Value) -> Result<&Map<String, Value>> {
    depth(value, 0)?;
    ensure!(
        serde_json::to_vec(value)?.len() <= LIMIT,
        "action_payload_too_large"
    );
    value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("invalid_action_payload"))
}
fn schema(value: &Value, rule: &Value, depth: usize) -> Result<()> {
    ensure!(depth <= 16, "invalid_action_payload_schema");
    let rules = rule
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("invalid_action_payload_schema"))?;
    ensure!(
        rules.keys().all(|k| matches!(
            k.as_str(),
            "type" | "properties" | "required" | "additionalProperties"
        )),
        "unsupported_action_payload_schema"
    );
    if let Some(types) = rules.get("type") {
        let types: Vec<&str> = if let Some(t) = types.as_str() {
            vec![t]
        } else {
            types
                .as_array()
                .ok_or_else(|| anyhow::anyhow!("invalid_action_payload_schema"))?
                .iter()
                .map(|t| {
                    t.as_str()
                        .ok_or_else(|| anyhow::anyhow!("invalid_action_payload_schema"))
                })
                .collect::<Result<_>>()?
        };
        ensure!(
            !types.is_empty()
                && types.iter().all(|t| matches!(
                    *t,
                    "null" | "object" | "array" | "string" | "boolean" | "integer" | "number"
                )),
            "invalid_action_payload_schema"
        );
        ensure!(
            types.iter().any(|t| match *t {
                "null" => value.is_null(),
                "object" => value.is_object(),
                "array" => value.is_array(),
                "string" => value.is_string(),
                "boolean" => value.is_boolean(),
                "number" => value.is_number(),
                "integer" => value.as_f64().is_some_and(|n| n.fract() == 0.0),
                _ => false,
            }),
            "invalid_action_payload"
        );
    }
    let properties = rules
        .get("properties")
        .map(|p| {
            p.as_object()
                .ok_or_else(|| anyhow::anyhow!("invalid_action_payload_schema"))
        })
        .transpose()?;
    let required = rules
        .get("required")
        .map(|r| {
            r.as_array()
                .ok_or_else(|| anyhow::anyhow!("invalid_action_payload_schema"))
        })
        .transpose()?;
    let additional = rules
        .get("additionalProperties")
        .map(|v| {
            v.as_bool()
                .ok_or_else(|| anyhow::anyhow!("unsupported_action_payload_schema"))
        })
        .transpose()?
        .unwrap_or(true);
    if properties.is_some() || required.is_some() || !additional {
        let values = value
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("invalid_action_payload"))?;
        if let Some(required) = required {
            for key in required {
                ensure!(
                    values.contains_key(
                        key.as_str()
                            .ok_or_else(|| anyhow::anyhow!("invalid_action_payload_schema"))?
                    ),
                    "invalid_action_payload"
                );
            }
        }
        for (key, value) in values {
            if let Some(rule) = properties.and_then(|p| p.get(key)) {
                schema(value, rule, depth + 1)?;
            } else {
                ensure!(additional, "invalid_action_payload");
            }
        }
    }
    Ok(())
}
/// Checks declaration gates before a caller opens any stored payload file.
pub fn authorize(policy: Option<&Value>, inline: bool, reference: Option<&str>) -> Result<()> {
    let policy = policy.map(validate_policy).transpose()?;
    if !inline && reference.is_none() {
        ensure!(
            policy.and_then(|p| p.get("required")) != Some(&json!(true)),
            "action_payload_required"
        );
        return Ok(());
    }
    let p = policy.ok_or_else(|| anyhow::anyhow!("action_payload_not_allowed"))?;
    if inline {
        ensure!(
            p.get("inline") == Some(&json!(true)),
            "inline_action_payload_not_allowed"
        );
    }
    if reference.is_some() {
        ensure!(
            p.get("references") == Some(&json!(true)),
            "referenced_action_payload_not_allowed"
        );
    }
    if inline && reference.is_some() {
        ensure!(
            p.get("allowMixed") == Some(&json!(true)),
            "mixed_action_payload_not_allowed"
        );
    }
    if let Some(id) = reference {
        ensure!(
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                && id != "."
                && id != "..",
            "invalid_action_payload_ref"
        );
    }
    Ok(())
}
/// `reference` is trusted supervisor input, never a body field. This function
/// neither reads a client path nor grants authority to read a reference.
pub fn resolve(
    policy: Option<&Value>,
    inline: Option<&Value>,
    reference: Option<(&str, &Value)>,
) -> Result<Payload> {
    authorize(policy, inline.is_some(), reference.map(|(id, _)| id))?;
    let policy = policy.map(validate_policy).transpose()?;
    if inline.is_none() && reference.is_none() {
        ensure!(
            policy.and_then(|p| p.get("required")) != Some(&json!(true)),
            "action_payload_required"
        );
        return Ok(Payload {
            value: json!({}),
            metadata: json!({"source":"none","referenceId":null,"inline":{}}),
        });
    }
    let policy = policy.ok_or_else(|| anyhow::anyhow!("action_payload_not_allowed"))?;
    ensure!(
        policy.keys().all(|k| matches!(
            k.as_str(),
            "required" | "inline" | "references" | "allowMixed" | "schema" | "recordInlineFields"
        )),
        "unsupported_action_payload_policy"
    );
    if inline.is_some() {
        ensure!(
            policy.get("inline") == Some(&json!(true)),
            "inline_action_payload_not_allowed"
        );
    }
    if reference.is_some() {
        ensure!(
            policy.get("references") == Some(&json!(true)),
            "referenced_action_payload_not_allowed"
        );
    }
    if inline.is_some() && reference.is_some() {
        ensure!(
            policy.get("allowMixed") == Some(&json!(true)),
            "mixed_action_payload_not_allowed"
        );
    }
    let mut values = Map::new();
    if let Some((id, reference)) = reference {
        ensure!(
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                && id != "."
                && id != "..",
            "invalid_action_payload_ref"
        );
        values.extend(bounded_object(reference)?.clone());
    }
    if let Some(inline) = inline {
        values.extend(bounded_object(inline)?.clone());
    }
    let value = Value::Object(values);
    bounded_object(&value)?;
    if let Some(rule) = policy.get("schema") {
        schema(&value, rule, 0)?;
    }
    let mut metadata = Map::new();
    if let Some(fields) = policy.get("recordInlineFields") {
        let Some(fields) = fields.as_array() else {
            bail!("invalid_action_payload_policy")
        };
        ensure!(fields.len() <= 128, "invalid_action_payload_policy");
        for field in fields {
            let field = field
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("invalid_action_payload_policy"))?;
            if let Some(v) = inline.and_then(|i| i.get(field)) {
                metadata.insert(field.into(), v.clone());
            }
        }
    }
    Ok(Payload {
        value,
        metadata: json!({"source":match (inline.is_some(),reference.is_some()) {(true,true)=>"mixed",(true,false)=>"inline",_=>"reference"},"referenceId":reference.map(|(id,_)| id),"inline":metadata}),
    })
}
