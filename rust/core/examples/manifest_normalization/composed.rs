//! Complete-object comparison recipe only. Never Runtime/discovery admission.
use anyhow::{Context, Result, ensure};
use lasso_native::manifest_normalization as m;
use serde::Serialize;
use serde_json::{Map, Value};
fn merge<T: Serialize>(out: &mut Map<String, Value>, partial: T) -> Result<()> {
    let value = m::decode_manifest(&serde_json::to_vec(&partial)?)?;
    for (key, value) in value
        .as_object()
        .context("partial metadata object required")?
    {
        ensure!(!out.contains_key(key), "overlapping qualification field");
        out.insert(key.clone(), value.clone());
    }
    Ok(())
}
fn index(key: &str) -> Option<u32> {
    let n = key.parse::<u32>().ok()?;
    (n < u32::MAX && n.to_string() == key).then_some(n)
}
pub(super) fn render(v: &Value) -> Result<String> {
    Ok(match v {
        Value::Null => "null".into(),
        Value::Bool(v) => v.to_string(),
        Value::String(v) => serde_json::to_string(v)?,
        Value::Number(v) => {
            let n = v.as_f64().context("finite qualification number required")?;
            ensure!(n.is_finite(), "finite qualification number required");
            ryu_js::Buffer::new().format(n).to_owned()
        }
        Value::Array(v) => format!(
            "[{}]",
            v.iter().map(render).collect::<Result<Vec<_>>>()?.join(",")
        ),
        Value::Object(v) => {
            let mut entries = v.iter().collect::<Vec<_>>();
            entries.sort_by_key(|(key, _)| (index(key).is_none(), index(key).unwrap_or(0)));
            format!(
                "{{{}}}",
                entries
                    .into_iter()
                    .map(|(key, value)| Ok(format!(
                        "{}:{}",
                        serde_json::to_string(key)?,
                        render(value)?
                    )))
                    .collect::<Result<Vec<_>>>()?
                    .join(",")
            )
        }
    })
}
pub(super) fn projection(v: &Value) -> Result<String> {
    let mut all = Map::new();
    macro_rules! add {
        ($name:ident) => {
            merge(&mut all, m::$name(v)?)?
        };
    }
    add!(header);
    add!(execution);
    add!(policies);
    add!(health);
    add!(network);
    add!(declarations);
    add!(interactive);
    add!(logs);
    add!(broker);
    add!(endpoints);
    add!(ingress);
    add!(captures);
    add!(hooks);
    add!(isolation);
    add!(updates);
    add!(actions);
    add!(setup);
    add!(files);
    if let Some(artifact) = m::artifact(v.get("artifact"))? {
        all.insert(
            "artifact".into(),
            m::decode_manifest(&serde_json::to_vec(&artifact)?)?,
        );
    }
    let mut out = Map::new();
    for key in [
        "id",
        "name",
        "description",
        "version",
        "role",
        "enabled",
        "autostart",
        "serviceorder",
        "execconfig",
        "depend_on",
        "requires",
        "provides",
        "healthcheck",
        "healthchecks",
        "outputvarregex",
        "env",
        "globalenv",
        "broker",
        "endpoints",
        "ingress",
        "ports",
        "portmapping",
        "urls",
        "logSources",
        "stdin",
        "terminal",
        "monitoring",
        "restartPolicy",
        "doctor",
        "hooks",
        "actions",
        "setup",
        "files",
        "isolation",
        "updates",
        "artifact",
        "install",
        "config",
        "execservice",
        "executable",
        "args",
        "commandline",
    ] {
        if let Some(v) = all.remove(key) {
            out.insert(key.into(), v);
        }
    }
    ensure!(all.is_empty(), "unmapped qualification field");
    let result = render(&Value::Object(out))?;
    ensure!(
        result.len() <= 4 * 1024 * 1024,
        "qualification output limit"
    );
    Ok(result)
}
