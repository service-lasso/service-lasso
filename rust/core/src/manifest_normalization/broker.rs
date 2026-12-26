//! Broker declaration metadata only, never credentials or grant authority.
use super::{LIMIT, declarations, execution, policies, required, service_id};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
const OPS: &[&str] = &["resolve", "create", "update", "rotate", "delete"];
const WRITE: &[&str] = &["create", "update", "rotate", "delete"];
#[derive(Serialize)]
pub struct BrokerMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    broker: Option<Value>,
}
fn object(v: &Value) -> Result<()> {
    ensure!(v.is_object(), "Broker object required");
    Ok(())
}
fn text(v: Option<&Value>) -> Result<Option<Value>> {
    v.map(|v| required(v).map(|s| Value::String(s.to_owned())))
        .transpose()
}
fn req(v: &Value, key: &str) -> Result<Value> {
    text(v.get(key))?.context("Broker text required")
}
fn enumeration(v: Option<&Value>, allowed: &[&str]) -> Result<Option<Value>> {
    v.map(|v| {
        let s = v.as_str().context("Broker enum required")?;
        ensure!(allowed.contains(&s), "Broker enum required");
        Ok(v.clone())
    })
    .transpose()
}
fn namespace(v: &Value) -> Result<Value> {
    let s = required(v)?;
    ensure!(
        regex::Regex::new(r"^[A-Za-z][A-Za-z0-9_-]*(?:/[A-Za-z0-9][A-Za-z0-9_.-]*)*$")?.is_match(s),
        "Broker namespace required"
    );
    Ok(Value::String(s.to_owned()))
}
fn reference(v: &Value) -> Result<Value> {
    let s = required(v)?;
    ensure!(
        regex::Regex::new(r"^[A-Za-z][A-Za-z0-9_-]*\.[A-Za-z0-9][A-Za-z0-9_.-]*$")?.is_match(s),
        "Broker reference required"
    );
    Ok(Value::String(s.to_owned()))
}
fn ns(v: &Value) -> Result<Value> {
    namespace(v.get("namespace").context("Broker namespace required")?)
}
fn rf(v: &Value) -> Result<Value> {
    reference(v.get("ref").context("Broker reference required")?)
}
fn insert(out: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(v) = value {
        out.insert(key.to_owned(), v);
    }
}
fn boolean(v: Option<&Value>) -> Result<Option<Value>> {
    Ok(policies::boolean(v)?.map(Value::Bool))
}
fn array(v: Option<&Value>, parse: impl Fn(&Value) -> Result<Value>) -> Result<Option<Value>> {
    v.map(|v| {
        v.as_array()
            .context("Broker array required")?
            .iter()
            .map(|v| {
                object(v)?;
                parse(v)
            })
            .collect::<Result<Vec<_>>>()
            .map(Value::Array)
    })
    .transpose()
}
fn strings(v: Option<&Value>) -> Result<Option<Value>> {
    v.map(|v| {
        v.as_array()
            .context("Broker text array required")?
            .iter()
            .map(|v| required(v).map(|s| Value::String(s.to_owned())))
            .collect::<Result<Vec<_>>>()
            .map(Value::Array)
    })
    .transpose()
}
fn values(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
fn unique(values: impl IntoIterator<Item = String>) -> Result<()> {
    let mut seen = BTreeSet::new();
    for v in values {
        ensure!(seen.insert(v), "duplicate Broker declaration");
    }
    Ok(())
}
fn unique_array(v: Option<&Value>) -> Result<()> {
    unique(
        values(v)
            .iter()
            .map(|v| v.as_str().expect("normalized text").to_owned()),
    )
}
fn validate_strings(v: Option<&Value>, parse: impl Fn(&Value) -> Result<Value>) -> Result<()> {
    for v in values(v) {
        parse(v)?;
    }
    Ok(())
}
fn allowed(v: Option<&Value>, options: &[&str]) -> Result<()> {
    for v in values(v) {
        ensure!(
            v.as_str().is_some_and(|s| options.contains(&s)),
            "Broker operation required"
        );
    }
    Ok(())
}
fn reaction(v: &Value, rotation: bool) -> Result<Value> {
    object(v)?;
    let mut out = Map::new();
    let key = if rotation { "authority" } else { "mode" };
    let options: &[&str] = if rotation {
        &["broker", "service", "external"]
    } else {
        &["restart", "reload", "action", "manual", "none"]
    };
    out.insert(
        key.into(),
        enumeration(v.get(key), options)?.context("Broker owner/mode required")?,
    );
    if rotation {
        for key in ["serviceId", "actionId", "rollbackActionId"] {
            insert(&mut out, key, text(v.get(key))?);
        }
        let count = ["serviceId", "actionId", "rollbackActionId"]
            .iter()
            .filter(|k| out.contains_key(**k))
            .count();
        ensure!(
            count == 0 || count == 3,
            "Broker rotation owner triple required"
        );
        ensure!(
            out["authority"] != "broker" || count == 0,
            "Broker rotation excludes service action"
        );
    } else {
        insert(&mut out, "actionId", text(v.get("actionId"))?);
    }
    insert(&mut out, "reason", text(v.get("reason"))?);
    Ok(Value::Object(out))
}
fn grants(v: &Value, id: &str) -> Result<Value> {
    object(v)?;
    let mut out = Map::new();
    let sid = text(v.get("serviceId"))?;
    ensure!(
        sid.as_ref().is_none_or(|s| s.as_str() == Some(id)),
        "Broker service identity mismatch"
    );
    insert(&mut out, "serviceId", sid);
    insert(&mut out, "workspace", text(v.get("workspace"))?);
    let grants = array(v.get("grants"), |v| {
        let mut out = Map::new();
        out.insert("namespace".into(), ns(v)?);
        insert(
            &mut out,
            "scope",
            enumeration(
                v.get("scope"),
                &["workspace", "service", "app", "shared", "global"],
            )?,
        );
        let refs = strings(v.get("refs"))?;
        validate_strings(refs.as_ref(), reference)?;
        unique_array(refs.as_ref())?;
        insert(&mut out, "refs", refs);
        let operations =
            strings(v.get("operations"))?.context("Broker grant operations required")?;
        ensure!(
            !values(Some(&operations)).is_empty(),
            "Broker grant operations required"
        );
        allowed(Some(&operations), OPS)?;
        unique_array(Some(&operations))?;
        out.insert("operations".into(), operations);
        out.insert("purpose".into(), req(v, "purpose")?);
        Ok(Value::Object(out))
    })?;
    unique(values(grants.as_ref()).iter().map(|v| {
        format!(
            "{}:{}:{}:{}",
            v["namespace"].as_str().unwrap(),
            v.get("scope").and_then(Value::as_str).unwrap_or(""),
            v.get("refs")
                .map(|r| values(Some(r))
                    .iter()
                    .map(|s| s.as_str().unwrap())
                    .collect::<Vec<_>>()
                    .join(","))
                .unwrap_or("*".into()),
            values(v.get("operations"))
                .iter()
                .map(|s| s.as_str().unwrap())
                .collect::<Vec<_>>()
                .join(",")
        )
    }))?;
    insert(&mut out, "grants", grants);
    Ok(Value::Object(out))
}
fn writeback(v: &Value) -> Result<Value> {
    object(v)?;
    let mut out = Map::new();
    let namespaces = strings(v.get("allowedNamespaces"))?;
    validate_strings(namespaces.as_ref(), namespace)?;
    insert(&mut out, "allowedNamespaces", namespaces);
    let operations = strings(v.get("allowedOperations"))?;
    allowed(operations.as_ref(), WRITE)?;
    insert(&mut out, "allowedOperations", operations);
    let refs = strings(v.get("allowedRefs"))?;
    validate_strings(refs.as_ref(), reference)?;
    unique_array(refs.as_ref())?;
    insert(&mut out, "allowedRefs", refs);
    insert(
        &mut out,
        "allowOverwrite",
        boolean(v.get("allowOverwrite"))?,
    );
    insert(&mut out, "auditReason", text(v.get("auditReason"))?);
    let secrets = array(v.get("generatedSecrets"), |v| {
        let mut out = Map::new();
        out.insert("ref".into(), rf(v)?);
        out.insert("source".into(), req(v, "source")?);
        insert(
            &mut out,
            "operation",
            enumeration(v.get("operation"), WRITE)?,
        );
        insert(&mut out, "required", boolean(v.get("required"))?);
        Ok(Value::Object(out))
    })?;
    unique(
        values(secrets.as_ref())
            .iter()
            .map(|v| v["ref"].as_str().unwrap().to_owned()),
    )?;
    insert(&mut out, "generatedSecrets", secrets);
    Ok(Value::Object(out))
}
fn parse(v: &Value, id: &str) -> Result<Value> {
    object(v)?;
    let mut material = Map::new();
    for key in ["files", "templates"] {
        if let Some(value) = v.get(key) {
            material.insert(key.into(), value.clone());
        }
    }
    let normalized = serde_json::to_value(declarations::declarations(
        &serde_json::json!({"install":material}),
    )?)?;
    let mut out = normalized["install"]
        .as_object()
        .context("Broker declarations required")?
        .clone();
    insert(&mut out, "enabled", boolean(v.get("enabled"))?);
    insert(
        &mut out,
        "namespace",
        v.get("namespace").map(namespace).transpose()?,
    );
    let buckets = array(v.get("buckets"), |v| {
        let mut out = Map::new();
        out.insert("namespace".into(), ns(v)?);
        insert(
            &mut out,
            "kind",
            enumeration(v.get("kind"), &["service", "app", "shared", "global"])?,
        );
        insert(&mut out, "description", text(v.get("description"))?);
        Ok(Value::Object(out))
    })?;
    unique(
        values(buckets.as_ref())
            .iter()
            .map(|v| v["namespace"].as_str().unwrap().to_owned()),
    )?;
    insert(&mut out, "buckets", buckets);
    let imports = array(v.get("imports"), |v| {
        let mut out = Map::new();
        out.insert("namespace".into(), ns(v)?);
        out.insert("ref".into(), rf(v)?);
        insert(&mut out, "as", text(v.get("as"))?);
        insert(&mut out, "required", boolean(v.get("required"))?);
        insert(
            &mut out,
            "rotationOwner",
            v.get("rotationOwner")
                .map(|v| reaction(v, true))
                .transpose()?,
        );
        insert(
            &mut out,
            "onChange",
            v.get("onChange").map(|v| reaction(v, false)).transpose()?,
        );
        Ok(Value::Object(out))
    })?;
    insert(&mut out, "imports", imports);
    let exports = array(v.get("exports"), |v| {
        let mut out = Map::new();
        out.insert("namespace".into(), ns(v)?);
        out.insert("ref".into(), rf(v)?);
        out.insert("source".into(), req(v, "source")?);
        insert(&mut out, "required", boolean(v.get("required"))?);
        Ok(Value::Object(out))
    })?;
    insert(&mut out, "exports", exports);
    insert(
        &mut out,
        "accessPolicy",
        v.get("accessPolicy").map(|v| grants(v, id)).transpose()?,
    );
    insert(
        &mut out,
        "writeback",
        v.get("writeback").map(writeback).transpose()?,
    );
    Ok(Value::Object(out))
}
fn contains(v: Option<&Value>, target: &Value) -> bool {
    values(v).contains(target)
}
fn access(b: &Value, ns: &Value, rf: &Value, op: &str) -> bool {
    values(b.get("accessPolicy").and_then(|v| v.get("grants")))
        .iter()
        .any(|v| {
            &v["namespace"] == ns
                && contains(v.get("operations"), &Value::String(op.into()))
                && (values(v.get("refs")).is_empty() || contains(v.get("refs"), rf))
        })
}
fn collisions(
    b: &Value,
    env: Option<&Map<String, Value>>,
    global: Option<&Map<String, Value>>,
) -> Result<()> {
    let imports = values(b.get("imports"));
    let exports = values(b.get("exports"));
    unique(
        imports
            .iter()
            .map(|v| v["ref"].as_str().unwrap().to_owned()),
    )?;
    unique(
        imports
            .iter()
            .filter_map(|v| v.get("as").and_then(Value::as_str).map(str::to_owned)),
    )?;
    unique(exports.iter().map(|v| {
        format!(
            "{}:{}",
            v["namespace"].as_str().unwrap(),
            v["ref"].as_str().unwrap()
        )
    }))?;
    for v in imports {
        ensure!(
            b.get("accessPolicy").is_none() || access(b, &v["namespace"], &v["ref"], "resolve"),
            "Broker resolve declaration required"
        );
        if let Some(alias) = v.get("as").and_then(Value::as_str) {
            ensure!(
                global.is_none_or(|g| !g.contains_key(alias)),
                "Broker global alias collision"
            );
            ensure!(
                env.and_then(|e| e.get(alias)).is_none_or(
                    |e| e.as_str() == Some(&format!("${{{}}}", v["ref"].as_str().unwrap()))
                ),
                "Broker environment alias collision"
            );
        }
    }
    let wb = b.get("writeback");
    for generated in values(wb.and_then(|v| v.get("generatedSecrets"))) {
        let export = exports
            .iter()
            .find(|e| e["ref"] == generated["ref"])
            .context("Broker generated export required")?;
        for (key, target) in [
            ("allowedNamespaces", &export["namespace"]),
            ("allowedRefs", &generated["ref"]),
        ] {
            let allowed = wb.and_then(|v| v.get(key));
            ensure!(
                values(allowed).is_empty() || contains(allowed, target),
                "Broker writeback target excluded"
            );
        }
        if let Some(op) = generated.get("operation") {
            let allowed = wb.and_then(|v| v.get("allowedOperations"));
            ensure!(
                values(allowed).is_empty() || contains(allowed, op),
                "Broker writeback operation excluded"
            );
        }
        ensure!(
            b.get("accessPolicy").is_none()
                || access(
                    b,
                    &export["namespace"],
                    &generated["ref"],
                    generated
                        .get("operation")
                        .and_then(Value::as_str)
                        .unwrap_or("create")
                ),
            "Broker writeback declaration required"
        );
    }
    Ok(())
}
/// Partial declarations only; never a Broker credential or authority constructor.
pub fn broker(v: &Value) -> Result<BrokerMetadata> {
    object(v)?;
    ensure!(serde_json::to_vec(v)?.len() <= LIMIT, "Broker input limit");
    let env = execution::mapping(v.get("env"), true)?;
    let global = execution::mapping(v.get("globalenv"), true)?;
    let broker = v
        .get("broker")
        .map(|b| {
            let id = service_id(v.get("id").context("manifest identity required")?)?;
            let b = parse(b, &id)?;
            collisions(&b, env.as_ref(), global.as_ref())?;
            Ok::<_, anyhow::Error>(b)
        })
        .transpose()?;
    let out = BrokerMetadata { broker };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "Broker output limit"
    );
    Ok(out)
}
