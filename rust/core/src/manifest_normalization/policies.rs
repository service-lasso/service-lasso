//! Numeric policy metadata only; never run a policy or persist this representation.
use super::LIMIT;
use anyhow::{Context, Result, ensure};
use serde::{Serialize, Serializer};
use serde_json::{Value, value::RawValue};
#[derive(Clone)]
pub(super) struct Whole(f64);
#[derive(Clone)]
pub(super) struct Finite(f64);
pub(super) fn finite(v: Option<&Value>) -> Result<Option<Finite>> {
    v.map(|v| {
        let n = v.as_f64().context("finite number required")?;
        ensure!(n.is_finite(), "finite number required");
        Ok(Finite(n))
    })
    .transpose()
}
impl Serialize for Finite {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut buffer = ryu_js::Buffer::new();
        let raw = RawValue::from_string(buffer.format(self.0).to_owned())
            .map_err(serde::ser::Error::custom)?;
        raw.serialize(serializer)
    }
}
impl Serialize for Whole {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        Finite(self.0).serialize(serializer)
    }
}
pub(super) fn whole(v: Option<&Value>, min: u32) -> Result<Option<Whole>> {
    v.map(|v| {
        let n = v.as_f64().context("policy number required")?;
        ensure!(
            n.is_finite() && n.fract() == 0.0 && n >= f64::from(min),
            "whole policy number required"
        );
        Ok(Whole(n))
    })
    .transpose()
}
pub(super) fn boolean(v: Option<&Value>) -> Result<Option<bool>> {
    v.map(|v| v.as_bool().context("policy boolean required"))
        .transpose()
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    monitoring: Option<Monitoring>,
    #[serde(skip_serializing_if = "Option::is_none")]
    restart_policy: Option<Restart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    execconfig: Option<Execution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    serviceorder: Option<Whole>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Monitoring {
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    interval_seconds: Option<Whole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unhealthy_threshold: Option<Whole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    startup_grace_seconds: Option<Whole>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Restart {
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on_crash: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on_unhealthy: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_attempts: Option<Whole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    backoff_seconds: Option<Whole>,
}
#[derive(Serialize)]
struct Execution {
    #[serde(skip_serializing_if = "Option::is_none")]
    serviceorder: Option<Whole>,
}
/// Partial policies. Use decode_manifest for original JSON numeric interpretation.
pub fn policies(v: &Value) -> Result<PolicyMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(serde_json::to_vec(v)?.len() <= LIMIT, "policy input limit");
    let monitoring = v
        .get("monitoring")
        .map(|v| -> Result<Monitoring> {
            ensure!(v.is_object(), "monitoring object required");
            Ok(Monitoring {
                enabled: boolean(v.get("enabled"))?,
                interval_seconds: whole(v.get("intervalSeconds"), 1)?,
                unhealthy_threshold: whole(v.get("unhealthyThreshold"), 1)?,
                startup_grace_seconds: whole(v.get("startupGraceSeconds"), 0)?,
            })
        })
        .transpose()?;
    let restart_policy = v
        .get("restartPolicy")
        .map(|v| -> Result<Restart> {
            ensure!(v.is_object(), "restart object required");
            Ok(Restart {
                enabled: boolean(v.get("enabled"))?,
                on_crash: boolean(v.get("onCrash"))?,
                on_unhealthy: boolean(v.get("onUnhealthy"))?,
                max_attempts: whole(v.get("maxAttempts"), 0)?,
                backoff_seconds: whole(v.get("backoffSeconds"), 0)?,
            })
        })
        .transpose()?;
    let execconfig = v
        .get("execconfig")
        .map(|v| -> Result<Execution> {
            ensure!(v.is_object(), "execution config required");
            Ok(Execution {
                serviceorder: whole(v.get("serviceorder"), 0)?,
            })
        })
        .transpose()?;
    let serviceorder = whole(v.get("serviceorder"), 0)?
        .or_else(|| execconfig.as_ref().and_then(|e| e.serviceorder.clone()));
    let out = PolicyMetadata {
        monitoring,
        restart_policy,
        execconfig,
        serviceorder,
    };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "policy output limit"
    );
    Ok(out)
}
