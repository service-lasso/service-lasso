//! Canonical metadata primitives only. Results never validate a whole manifest
//! or grant filesystem, discovery, execution, catalog or writer authority.
mod actions;
mod artifact;
mod broker;
mod capture_syntax;
mod captures;
mod declarations;
mod decode;
mod endpoints;
mod execution;
mod files;
mod health;
mod hooks;
mod ingress;
mod interactive;
mod isolation;
mod json_metadata;
mod logs;
mod network;
mod policies;
mod setup;
mod updates;
pub use actions::{ActionMetadata, actions};
use anyhow::{Context, Result, ensure};
pub use artifact::{ArtifactMetadata, artifact};
pub use broker::{BrokerMetadata, broker};
pub use captures::{CaptureMetadata, captures};
pub use declarations::{DeclarationMetadata, declarations};
pub use decode::decode_manifest;
pub use endpoints::{EndpointMetadata, endpoints};
pub use execution::{ExecutionMetadata, execution};
pub use files::{FilesMetadata, files};
pub use health::{HealthMetadata, health};
pub use hooks::{HookMetadata, hooks};
pub use ingress::{IngressMetadata, ingress};
pub use interactive::{InteractiveMetadata, interactive};
pub use isolation::{IsolationMetadata, isolation};
pub use logs::{LogMetadata, logs};
pub use network::{NetworkMetadata, network};
pub use policies::{PolicyMetadata, policies};
use serde::Serialize;
use serde_json::Value;
pub use setup::{SetupMetadata, setup};
pub use updates::{UpdateMetadata, updates};

const LIMIT: usize = 4 * 1024 * 1024;
fn trim(value: &str) -> &str {
    value.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}')
}
fn required(value: &Value) -> Result<&str> {
    let value = trim(value.as_str().context("required metadata text")?);
    ensure!(!value.is_empty(), "empty metadata text");
    Ok(value)
}
/// Parses canonical metadata syntax. Existing native path admission stays
/// separate; this function never resolves or opens the returned identifier.
pub fn service_id(value: &Value) -> Result<String> {
    let id = required(value)?;
    let name = id.strip_prefix('@').unwrap_or(id);
    ensure!(
        id.len() <= 128
            && name
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            && !id.ends_with('.'),
        "invalid canonical service identity"
    );
    let stem = name.split('.').next().unwrap().to_ascii_uppercase();
    let numbered = stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && (b'1'..=b'9').contains(&stem.as_bytes()[3]);
    ensure!(
        !numbered && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL"),
        "reserved canonical service identity"
    );
    Ok(id.to_owned())
}
/// Partial canonical header metadata. Other known domains remain unvalidated.
/// This type cannot be passed to Runtime or used as manifest acceptance.
#[derive(Serialize)]
pub struct Header {
    id: String,
    name: String,
    description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    autostart: Option<bool>,
}
/// Normalize only the canonical header. Callers must separately validate all
/// other manifest domains and retain native physical-path/alias safeguards.
pub fn header(value: &Value) -> Result<Header> {
    ensure!(value.is_object(), "manifest metadata object required");
    ensure!(
        serde_json::to_vec(value)?.len() <= LIMIT,
        "metadata input limit"
    );
    let id = service_id(&value["id"])?;
    ensure!(
        value.get("schedules").is_none(),
        "top-level schedules unsupported"
    );
    let role = value
        .get("role")
        .map(|role| {
            let role = role.as_str().context("invalid service role")?;
            ensure!(
                matches!(role, "service" | "provider"),
                "invalid service role"
            );
            Ok::<_, anyhow::Error>(role.to_owned())
        })
        .transpose()?;
    let result = Header {
        id,
        name: required(&value["name"])?.to_owned(),
        description: required(&value["description"])?.to_owned(),
        // The canonical top-level parser deliberately omits wrong optional
        // types here. Nested strict optional booleans are a different primitive.
        version: value["version"].as_str().map(str::to_owned),
        role,
        enabled: value["enabled"].as_bool(),
        autostart: value["autostart"].as_bool(),
    };
    ensure!(
        serde_json::to_vec(&result)?.len() <= LIMIT,
        "metadata output limit"
    );
    Ok(result)
}
