//! Setup declarations only, never command, provider or writer authority.
use super::{
    LIMIT,
    artifact::{entries, index},
    execution::mapping,
    files::relative,
    policies::{Whole, whole},
    required, trim,
};
use anyhow::{Context, Result, ensure};
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Map, Value};
#[derive(Serialize)]
pub struct SetupMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    setup: Option<Setup>,
}
#[derive(Serialize)]
struct Setup {
    #[serde(skip_serializing_if = "Option::is_none")]
    steps: Option<Steps>,
}
struct Steps(Vec<(String, Step)>);
impl Serialize for Steps {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, step) in &self.0 {
            map.serialize_entry(key, step)?;
        }
        map.end()
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Step {
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "depend_on")]
    depend_on: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    execservice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    executable: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    args: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    commandline: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    env: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout_seconds: Option<Whole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rerun: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    creates: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fingerprint: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outputs: Option<Vec<String>>,
}
fn optional_text(v: Option<&Value>) -> Result<Option<String>> {
    v.map(|v| required(v).map(str::to_owned)).transpose()
}
fn text(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(|s| trim(s).to_owned())
}
fn strings(
    v: Option<&Value>,
    nonempty: bool,
    bounded: bool,
    path: bool,
) -> Result<Option<Vec<String>>> {
    v.map(|v| {
        let a = v.as_array().context("setup array required")?;
        ensure!(!bounded || (1..=32).contains(&a.len()), "setup array size");
        a.iter()
            .map(|v| {
                if path {
                    return relative(v);
                }
                if nonempty {
                    return required(v).map(str::to_owned);
                }
                Ok(trim(v.as_str().context("setup text required")?).to_owned())
            })
            .collect()
    })
    .transpose()
}
fn step(v: &Value) -> Result<Step> {
    ensure!(v.is_object(), "setup step object required");
    let rerun = v
        .get("rerun")
        .map(|v| {
            let s = v.as_str().context("setup rerun required")?;
            ensure!(
                ["manual", "ifMissing", "always", "ifChanged"].contains(&s),
                "setup rerun required"
            );
            Ok::<_, anyhow::Error>(s.to_owned())
        })
        .transpose()?;
    let fingerprint = strings(v.get("fingerprint"), true, true, false)?;
    ensure!(
        rerun.as_deref() != Some("ifChanged") || fingerprint.is_some(),
        "setup fingerprint required"
    );
    Ok(Step {
        description: text(v.get("description")),
        depend_on: strings(v.get("depend_on"), true, false, false)?,
        execservice: optional_text(v.get("execservice"))?,
        executable: text(v.get("executable")),
        args: strings(v.get("args"), false, false, false)?,
        commandline: mapping(v.get("commandline"), false)?,
        cwd: optional_text(v.get("cwd"))?,
        env: mapping(v.get("env"), true)?,
        timeout_seconds: whole(v.get("timeoutSeconds"), 1)?,
        rerun,
        creates: strings(v.get("creates"), true, true, true)?,
        fingerprint,
        outputs: strings(v.get("outputs"), true, true, true)?,
    })
}
/// Partial setup metadata; no paths are opened or commands executed.
pub fn setup(v: &Value) -> Result<SetupMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(serde_json::to_vec(v)?.len() <= LIMIT, "setup input limit");
    let dependencies = strings(v.get("depend_on"), true, false, false)?.unwrap_or_default();
    let setup = v
        .get("setup")
        .map(|v| -> Result<Setup> {
            ensure!(v.is_object(), "setup object required");
            let steps = v
                .get("steps")
                .map(|v| {
                    let map = v.as_object().context("setup steps object required")?;
                    let mut out: Vec<(String, Step)> = Vec::new();
                    for (key, value) in entries(map) {
                        let key = trim(key);
                        ensure!(!key.is_empty(), "setup step id required");
                        let step = step(value)?;
                        if let Some((_, previous)) = out.iter_mut().find(|(k, _)| k == key) {
                            *previous = step;
                        } else {
                            out.push((key.to_owned(), step));
                        }
                    }
                    for (_, value) in &out {
                        if let Some(provider) = &value.execservice {
                            ensure!(
                                dependencies.contains(provider)
                                    || value
                                        .depend_on
                                        .as_ref()
                                        .is_some_and(|a| a.contains(provider)),
                                "undeclared setup provider"
                            );
                        }
                    }
                    out.sort_by_key(|(key, _)| (index(key).is_none(), index(key).unwrap_or(0)));
                    Ok::<_, anyhow::Error>(Steps(out))
                })
                .transpose()?;
            Ok(Setup { steps })
        })
        .transpose()?;
    let out = SetupMetadata { setup };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "setup output limit"
    );
    Ok(out)
}
