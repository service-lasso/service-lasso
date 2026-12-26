//! Healthcheck declarations only. Never probe, resolve or claim readiness.
use super::{
    LIMIT,
    execution::mapping,
    policies::{Finite, Whole, boolean, finite, whole},
    required,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::HashSet;
#[derive(Serialize)]
pub struct HealthMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    healthcheck: Option<Check>,
    #[serde(skip_serializing_if = "Option::is_none")]
    healthchecks: Option<Vec<Check>>,
}
#[derive(Clone, Serialize)]
struct Check {
    #[serde(flatten)]
    kind: Kind,
    #[serde(flatten)]
    shared: Shared,
}
#[derive(Clone, Serialize)]
struct Shared {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    required: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    interval: Option<Whole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retries: Option<Whole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    start_period: Option<Whole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout: Option<Whole>,
}
#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Kind {
    Process,
    Http {
        url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        expected_status: Option<Finite>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cookies: Option<Map<String, Value>>,
    },
    Tcp {
        #[serde(skip_serializing_if = "Option::is_none")]
        address: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        host: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        port: Option<Value>,
    },
    Udp {
        #[serde(skip_serializing_if = "Option::is_none")]
        address: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        host: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        port: Option<Value>,
        send: String,
        expect: String,
    },
    File {
        file: String,
    },
    Variable {
        variable: String,
    },
}
fn text(v: &Value, key: &str) -> Result<String> {
    Ok(required(v.get(key).context("health text required")?)?.into())
}
fn optional(v: Option<&Value>) -> Result<Option<String>> {
    v.map(|v| required(v).map(str::to_owned)).transpose()
}
fn check(v: &Value, plural: bool) -> Result<Check> {
    ensure!(v.is_object(), "health object required");
    let id = if plural {
        Some(text(v, "id")?)
    } else {
        optional(v.get("id"))?
    };
    let required_flag = boolean(v.get("required"))?.or(plural.then_some(true));
    let shared = Shared {
        id,
        required: required_flag,
        interval: whole(v.get("interval"), 1)?,
        retries: whole(v.get("retries"), 1)?,
        start_period: whole(v.get("start_period"), 0)?,
        timeout: whole(v.get("timeout"), 1)?,
    };
    let kind = match v.get("type").and_then(Value::as_str) {
        Some("process") => Kind::Process,
        Some("http") => Kind::Http {
            url: text(v, "url")?,
            expected_status: finite(v.get("expected_status").filter(|v| v.is_number()))?,
            cookies: mapping(v.get("cookies"), false)?,
        },
        Some(kind @ ("tcp" | "udp")) => {
            if kind == "tcp" {
                ensure!(
                    v.get("tcphost").is_none() && v.get("tcpport").is_none(),
                    "removed TCP aliases"
                );
            }
            let has_address = v.get("address").is_some();
            let has_host = v.get("host").is_some();
            let has_port = v.get("port").is_some();
            ensure!(
                !(has_address && (has_host || has_port)) && has_host == has_port,
                "mixed health location"
            );
            ensure!(
                kind != "udp" || has_address || has_host,
                "UDP location required"
            );
            let address = optional(v.get("address"))?;
            let host = optional(v.get("host"))?;
            let port = v
                .get("port")
                .map(|v| -> Result<Value> {
                    if v.is_string() {
                        return Ok(Value::String(required(v)?.into()));
                    }
                    let n = v.as_f64().context("health port required")?;
                    ensure!(
                        n.fract() == 0.0 && (1.0..=65535.0).contains(&n),
                        "health port bounds"
                    );
                    Ok(Value::from(n as u32))
                })
                .transpose()?;
            if kind == "tcp" {
                Kind::Tcp {
                    address,
                    host,
                    port,
                }
            } else {
                Kind::Udp {
                    address,
                    host,
                    port,
                    send: text(v, "send")?,
                    expect: text(v, "expect")?,
                }
            }
        }
        Some("file") => Kind::File {
            file: text(v, "file")?,
        },
        Some("variable") => Kind::Variable {
            variable: text(v, "variable")?,
        },
        _ => anyhow::bail!("unknown health type"),
    };
    Ok(Check { kind, shared })
}
/// Partial declarations; runtime Check grammar remains an independent contract.
pub fn health(v: &Value) -> Result<HealthMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(serde_json::to_vec(v)?.len() <= LIMIT, "health input limit");
    let provider = match v.get("role") {
        None => false,
        Some(v) if v == "service" => false,
        Some(v) if v == "provider" => true,
        _ => anyhow::bail!("unknown influencing role"),
    };
    ensure!(
        !(v.get("healthcheck").is_some() && v.get("healthchecks").is_some()),
        "conflicting health declarations"
    );
    let mut healthcheck = v.get("healthcheck").map(|v| check(v, false)).transpose()?;
    let healthchecks = v
        .get("healthchecks")
        .map(|v| -> Result<Vec<Check>> {
            let values = v
                .as_array()
                .filter(|v| !v.is_empty())
                .context("nonempty health array required")?;
            let mut ids = HashSet::new();
            values
                .iter()
                .map(|v| {
                    let item = check(v, true)?;
                    ensure!(ids.insert(item.shared.id.clone()), "duplicate health id");
                    Ok(item)
                })
                .collect()
        })
        .transpose()?;
    if let Some(checks) = &healthchecks {
        healthcheck = if provider {
            checks
                .iter()
                .find(|v| v.shared.required != Some(false) && !matches!(v.kind, Kind::Process))
        } else {
            checks
                .iter()
                .find(|v| v.shared.required != Some(false))
                .or_else(|| checks.first())
        }
        .cloned();
    }
    let out = HealthMetadata {
        healthcheck,
        healthchecks,
    };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "health output limit"
    );
    Ok(out)
}
