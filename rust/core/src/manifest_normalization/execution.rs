//! Dependency/command-string metadata only. Never resolve, export or execute it.
use super::{
    artifact::{entries, ordered},
    required, trim,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Map, Value};
#[derive(Serialize)]
pub struct ExecutionMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    depend_on: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    requires: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provides: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    env: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    globalenv: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    execservice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    executable: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    args: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    commandline: Option<Map<String, Value>>,
}
fn strings(value: Option<&Value>, nonempty: bool) -> Result<Option<Vec<String>>> {
    value
        .map(|v| {
            v.as_array()
                .context("string array required")?
                .iter()
                .map(|v| {
                    let text = v.as_str().context("array text required")?;
                    if nonempty {
                        required(v)?;
                    }
                    Ok(trim(text).to_owned())
                })
                .collect()
        })
        .transpose()
}
pub(super) fn mapping(
    value: Option<&Value>,
    environment: bool,
) -> Result<Option<Map<String, Value>>> {
    value
        .map(|v| {
            let source = v.as_object().context("metadata map required")?;
            let mut out = Map::new();
            for (key, value) in entries(source) {
                ensure!(
                    value.is_string()
                        || environment
                            && value.as_array().is_some_and(|v| v
                                .iter()
                                .all(|v| v.as_str().is_some_and(|s| !trim(s).is_empty()))),
                    "invalid metadata map value"
                );
                // Values remain exact; this never resolves selectors or reads env.
                out.insert(trim(key).into(), value.clone());
            }
            Ok(ordered(out))
        })
        .transpose()
}
fn optional_text(value: Option<&Value>) -> Result<Option<String>> {
    value.map(|v| required(v).map(str::to_owned)).transpose()
}
/// Partial strings only; remaining domains and Broker collisions stay unvalidated.
pub fn execution(value: &Value) -> Result<ExecutionMetadata> {
    ensure!(value.is_object(), "metadata object required");
    ensure!(
        serde_json::to_vec(value)?.len() <= super::LIMIT,
        "execution input limit"
    );
    let depend_on = strings(value.get("depend_on"), true)?;
    let execservice = optional_text(value.get("execservice"))?;
    if let Some(provider) = &execservice {
        ensure!(
            depend_on.as_ref().is_some_and(|v| v.contains(provider)),
            "undeclared execution provider"
        );
    }
    let result = ExecutionMetadata {
        depend_on,
        requires: mapping(value.get("requires"), false)?,
        provides: mapping(value.get("provides"), false)?,
        env: mapping(value.get("env"), true)?,
        globalenv: mapping(value.get("globalenv"), true)?,
        execservice,
        executable: optional_text(value.get("executable"))?,
        args: strings(value.get("args"), false)?,
        commandline: mapping(value.get("commandline"), false)?,
    };
    ensure!(
        serde_json::to_vec(&result)?.len() <= super::LIMIT,
        "execution output limit"
    );
    Ok(result)
}
