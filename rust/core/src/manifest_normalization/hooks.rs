//! Hook metadata only. No commands, environment lookup or repair authority.
use super::{
    LIMIT,
    execution::mapping,
    policies::{Whole, boolean, whole},
    required, trim,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Map, Value};
#[derive(Serialize)]
pub struct HookMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    doctor: Option<Doctor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hooks: Option<Hooks>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Step {
    name: String,
    command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    args: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout_seconds: Option<Whole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure_policy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    env: Option<Map<String, Value>>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Doctor {
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout_seconds: Option<Whole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure_policy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    steps: Option<Vec<Step>>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Hooks {
    #[serde(skip_serializing_if = "Option::is_none")]
    pre_restart: Option<Vec<Step>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    post_restart: Option<Vec<Step>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pre_upgrade: Option<Vec<Step>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    post_upgrade: Option<Vec<Step>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rollback: Option<Vec<Step>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on_failure: Option<Vec<Step>>,
}
fn failure(v: Option<&Value>) -> Result<Option<String>> {
    v.map(|v| {
        let text = v.as_str().context("failure policy required")?;
        ensure!(
            ["block", "warn", "continue"].contains(&text),
            "invalid failure policy"
        );
        Ok(text.into())
    })
    .transpose()
}
fn steps(v: Option<&Value>) -> Result<Option<Vec<Step>>> {
    v.map(|v| {
        v.as_array()
            .context("steps array required")?
            .iter()
            .map(|v| {
                ensure!(v.is_object(), "step object required");
                let args = v
                    .get("args")
                    .map(|v| {
                        v.as_array()
                            .context("step args required")?
                            .iter()
                            .map(|v| {
                                v.as_str()
                                    .map(|v| trim(v).to_owned())
                                    .context("step arg text required")
                            })
                            .collect::<Result<_>>()
                    })
                    .transpose()?;
                Ok(Step {
                    name: required(v.get("name").context("step name required")?)?.into(),
                    command: required(v.get("command").context("step command required")?)?.into(),
                    args,
                    cwd: v.get("cwd").and_then(Value::as_str).map(|v| trim(v).into()),
                    timeout_seconds: whole(v.get("timeoutSeconds"), 1)?,
                    failure_policy: failure(v.get("failurePolicy"))?,
                    env: mapping(v.get("env"), true)?,
                })
            })
            .collect()
    })
    .transpose()
}
/// Partial declarations, never a Doctor plan or executable command.
pub fn hooks(v: &Value) -> Result<HookMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(serde_json::to_vec(v)?.len() <= LIMIT, "hook input limit");
    let doctor = v
        .get("doctor")
        .map(|v| -> Result<Doctor> {
            ensure!(v.is_object(), "doctor object required");
            Ok(Doctor {
                enabled: boolean(v.get("enabled"))?,
                timeout_seconds: whole(v.get("timeoutSeconds"), 1)?,
                failure_policy: failure(v.get("failurePolicy"))?,
                steps: steps(v.get("steps"))?,
            })
        })
        .transpose()?;
    let hooks = v
        .get("hooks")
        .map(|v| -> Result<Hooks> {
            let object = v.as_object().context("hooks object required")?;
            ensure!(
                object.keys().all(|k| [
                    "preRestart",
                    "postRestart",
                    "preUpgrade",
                    "postUpgrade",
                    "rollback",
                    "onFailure"
                ]
                .contains(&k.as_str())),
                "unsupported hook phase"
            );
            Ok(Hooks {
                pre_restart: steps(v.get("preRestart"))?,
                post_restart: steps(v.get("postRestart"))?,
                pre_upgrade: steps(v.get("preUpgrade"))?,
                post_upgrade: steps(v.get("postUpgrade"))?,
                rollback: steps(v.get("rollback"))?,
                on_failure: steps(v.get("onFailure"))?,
            })
        })
        .transpose()?;
    let out = HookMetadata { doctor, hooks };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "hook output limit"
    );
    Ok(out)
}
