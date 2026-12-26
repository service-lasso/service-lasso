//! Update declarations, not scheduling, trust or installation authority.
use super::{
    LIMIT, artifact,
    policies::{self, Whole},
    required, trim,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;
#[derive(Serialize)]
pub struct UpdateMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    updates: Option<Policy>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Policy {
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    track: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    check_interval_seconds: Option<Whole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    install_window: Option<Window>,
    #[serde(skip_serializing_if = "Option::is_none")]
    running_service: Option<String>,
}
#[derive(Serialize)]
struct Window {
    #[serde(skip_serializing_if = "Option::is_none")]
    days: Option<Vec<String>>,
    start: String,
    end: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    timezone: Option<String>,
}
fn enumeration(v: Option<&Value>, allowed: &[&str]) -> Result<Option<String>> {
    v.map(|v| {
        let text = v.as_str().context("update enum required")?;
        ensure!(allowed.contains(&text), "update enum required");
        Ok(text.to_owned())
    })
    .transpose()
}
fn time(v: Option<&Value>) -> Result<String> {
    let text = required(v.context("time required")?)?;
    let b = text.as_bytes();
    ensure!(
        b.len() == 5
            && b[2] == b':'
            && b[0].is_ascii_digit()
            && b[1].is_ascii_digit()
            && b[3].is_ascii_digit()
            && b[4].is_ascii_digit()
            && &text[..2] <= "23"
            && &text[3..] <= "59",
        "time required"
    );
    Ok(text.to_owned())
}
fn window(v: &Value) -> Result<Window> {
    ensure!(v.is_object(), "update window object required");
    Ok(Window {
        days: v
            .get("days")
            .map(|v| {
                v.as_array()
                    .context("weekday array required")?
                    .iter()
                    .map(|v| {
                        let day = v.as_str().context("weekday required")?;
                        ensure!(
                            ["mon", "tue", "wed", "thu", "fri", "sat", "sun"].contains(&day),
                            "weekday required"
                        );
                        Ok(day.to_owned())
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .transpose()?,
        start: time(v.get("start"))?,
        end: time(v.get("end"))?,
        timezone: v
            .get("timezone")
            .and_then(Value::as_str)
            .map(|s| trim(s).to_owned()),
    })
}
/// Partial update policy metadata; never an update plan or catalog selection.
pub fn updates(v: &Value) -> Result<UpdateMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(serde_json::to_vec(v)?.len() <= LIMIT, "update input limit");
    let artifact = artifact::artifact(v.get("artifact"))?;
    let updates = v
        .get("updates")
        .map(|v| -> Result<Policy> {
            ensure!(v.is_object(), "update object required");
            let enabled = policies::boolean(v.get("enabled"))?;
            let mode = enumeration(
                v.get("mode"),
                &["disabled", "notify", "download", "install"],
            )?;
            let track = v
                .get("track")
                .map(|v| required(v).map(str::to_owned))
                .transpose()?;
            let check_interval_seconds = policies::whole(v.get("checkIntervalSeconds"), 60)?;
            let install_window = v.get("installWindow").map(window).transpose()?;
            let running_service = enumeration(
                v.get("runningService"),
                &["skip", "require-stopped", "stop-start", "restart"],
            )?;
            ensure!(
                enabled != Some(false) || mode.as_deref().is_none_or(|m| m == "disabled"),
                "disabled update mode"
            );
            ensure!(
                enabled != Some(true) || mode.as_deref() != Some("disabled"),
                "enabled update mode"
            );
            ensure!(
                mode.as_deref() != Some("disabled")
                    || track.as_deref().is_none_or(|t| t == "pinned"),
                "disabled update track"
            );
            ensure!(
                mode.as_deref() == Some("install")
                    || install_window.is_none() && running_service.is_none(),
                "install-only update metadata"
            );
            if matches!(mode.as_deref(), Some("notify" | "download" | "install")) {
                ensure!(
                    artifact.is_some() && track.as_deref().is_some_and(|t| t != "pinned"),
                    "active update source required"
                );
            }
            ensure!(
                mode.as_deref() != Some("install")
                    || install_window.is_some() && running_service.is_some(),
                "install window and running policy required"
            );
            Ok(Policy {
                enabled,
                mode,
                track,
                check_interval_seconds,
                install_window,
                running_service,
            })
        })
        .transpose()?;
    let out = UpdateMetadata { updates };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "update output limit"
    );
    Ok(out)
}
