//! Isolation declarations only: never evaluate capabilities or create isolation.
use super::{
    LIMIT,
    files::relative,
    policies::{Whole, whole},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;
#[derive(Serialize)]
pub struct IsolationMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    isolation: Option<Isolation>,
}
#[derive(Serialize)]
struct Isolation {
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    require: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    workspace: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    limits: Option<Limits>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Limits {
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu_percent: Option<Whole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_mb: Option<Whole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pids: Option<Whole>,
}
fn enumeration(v: Option<&Value>, allowed: &[&str]) -> Result<Option<String>> {
    v.map(|v| {
        let text = v.as_str().context("isolation enum required")?;
        ensure!(allowed.contains(&text), "unknown isolation enum");
        Ok(text.into())
    })
    .transpose()
}
/// Partial metadata; no host capability or execution assurance follows.
pub fn isolation(v: &Value) -> Result<IsolationMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(
        serde_json::to_vec(v)?.len() <= LIMIT,
        "isolation input limit"
    );
    let isolation = v
        .get("isolation")
        .map(|v| -> Result<Isolation> {
            let object = v.as_object().context("isolation object required")?;
            ensure!(
                object
                    .keys()
                    .all(|k| ["mode", "require", "workspace", "limits"].contains(&k.as_str())),
                "unknown isolation field"
            );
            let mode = enumeration(v.get("mode"), &["direct", "compose-scripts"])?;
            let require = enumeration(
                v.get("require"),
                &["none", "limits", "dedicated-user", "hardened"],
            )?;
            let workspace = v
                .get("workspace")
                .map(|v| {
                    v.as_array()
                        .context("workspace array required")?
                        .iter()
                        .map(relative)
                        .collect::<Result<_>>()
                })
                .transpose()?;
            let limits = v
                .get("limits")
                .map(|v| -> Result<Limits> {
                    let object = v.as_object().context("limits object required")?;
                    ensure!(
                        object
                            .keys()
                            .all(|k| ["cpuPercent", "memoryMb", "pids"].contains(&k.as_str())),
                        "unknown limits field"
                    );
                    let cpu_percent = whole(v.get("cpuPercent"), 1)?;
                    ensure!(
                        v.get("cpuPercent")
                            .is_none_or(|v| v.as_f64().is_some_and(|n| n <= 100.0)),
                        "CPU bound"
                    );
                    Ok(Limits {
                        cpu_percent,
                        memory_mb: whole(v.get("memoryMb"), 1)?,
                        pids: whole(v.get("pids"), 1)?,
                    })
                })
                .transpose()?;
            Ok(Isolation {
                mode,
                require,
                workspace,
                limits,
            })
        })
        .transpose()?;
    let out = IsolationMetadata { isolation };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "isolation output limit"
    );
    Ok(out)
}
