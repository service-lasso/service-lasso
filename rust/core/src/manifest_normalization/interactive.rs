//! Metadata only. This never allocates a terminal or delivers stdin.
use super::LIMIT;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;
#[derive(Serialize)]
pub struct InteractiveMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    stdin: Option<Stdin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    terminal: Option<Terminal>,
}
#[derive(Serialize)]
struct Stdin {
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Terminal {
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    rows: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cols: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    read_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    idle_timeout_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_session_ms: Option<u32>,
}
fn boolean(v: Option<&Value>) -> Result<Option<bool>> {
    v.map(|v| v.as_bool().context("boolean required"))
        .transpose()
}
fn bounded(v: Option<&Value>, min: u32, max: u32) -> Result<Option<u32>> {
    v.map(|v| {
        let n = v.as_f64().context("number required")?;
        ensure!(
            n.fract() == 0.0 && n >= f64::from(min) && n <= f64::from(max),
            "bounded integer required"
        );
        Ok(n as u32)
    })
    .transpose()
}
/// Partial interactive declarations; no process or whole-manifest authority.
pub fn interactive(v: &Value) -> Result<InteractiveMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(
        serde_json::to_vec(v)?.len() <= LIMIT,
        "interactive input limit"
    );
    let stdin = v
        .get("stdin")
        .map(|v| -> Result<Stdin> {
            ensure!(v.is_object(), "stdin object required");
            let provider = v
                .get("provider")
                .map(|v| {
                    ensure!(v.as_str() == Some("direct"), "unknown stdin provider");
                    Ok(String::from("direct"))
                })
                .transpose()?;
            Ok(Stdin {
                enabled: boolean(v.get("enabled"))?.context("enabled required")?,
                provider,
            })
        })
        .transpose()?;
    let terminal = v
        .get("terminal")
        .map(|v| -> Result<Terminal> {
            ensure!(v.is_object(), "terminal object required");
            Ok(Terminal {
                enabled: boolean(v.get("enabled"))?.context("enabled required")?,
                rows: bounded(v.get("rows"), 1, 1000)?,
                cols: bounded(v.get("cols"), 1, 1000)?,
                read_only: boolean(v.get("readOnly"))?,
                idle_timeout_ms: bounded(v.get("idleTimeoutMs"), 60000, 86400000)?,
                max_session_ms: bounded(v.get("maxSessionMs"), 3600000, 604800000)?,
            })
        })
        .transpose()?;
    let output = InteractiveMetadata { stdin, terminal };
    ensure!(
        serde_json::to_vec(&output)?.len() <= LIMIT,
        "interactive output limit"
    );
    Ok(output)
}
