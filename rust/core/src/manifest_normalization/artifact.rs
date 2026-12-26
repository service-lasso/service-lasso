//! Canonical artifact metadata only. Never a catalog Selection or release permit.
use super::{required, trim};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Map, Value};

#[derive(Serialize)]
pub struct ArtifactMetadata {
    kind: &'static str,
    source: Source,
    platforms: Map<String, Value>,
}
#[derive(Serialize)]
struct Source {
    #[serde(rename = "type")]
    kind: &'static str,
    repo: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    channel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tag: Option<String>,
    #[serde(
        rename = "serviceManifestAssetUrl",
        skip_serializing_if = "Option::is_none"
    )]
    service_manifest_asset_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_base_url: Option<String>,
}
#[derive(Serialize)]
struct Platform {
    #[serde(rename = "assetName", skip_serializing_if = "Option::is_none")]
    asset_name: Option<String>,
    #[serde(rename = "assetUrl", skip_serializing_if = "Option::is_none")]
    asset_url: Option<String>,
    #[serde(rename = "archiveType")]
    archive_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    args: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checksum: Option<Checksum>,
}
#[derive(Serialize)]
struct Checksum {
    algorithm: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(rename = "assetName", skip_serializing_if = "Option::is_none")]
    asset_name: Option<String>,
}
fn optional_text(value: &Value) -> Option<String> {
    value.as_str().map(|s| trim(s).to_owned())
}
fn optional_nonempty(value: &Value, key: &str) -> Result<Option<String>> {
    value
        .get(key)
        .map(|v| required(v).map(str::to_owned))
        .transpose()
}
// JavaScript's own integer-index keys precede other keys, in numeric order.
pub(super) fn index(key: &str) -> Option<u32> {
    let index = key.parse::<u32>().ok()?;
    (index < u32::MAX && index.to_string() == key).then_some(index)
}
pub(super) fn entries(value: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut entries = value.iter().collect::<Vec<_>>();
    entries.sort_by_key(|(key, _)| (index(key).is_none(), index(key).unwrap_or(0)));
    entries
}
pub(super) fn ordered(value: Map<String, Value>) -> Map<String, Value> {
    let mut entries = value.into_iter().collect::<Vec<_>>();
    entries.sort_by_key(|(key, _)| (index(key).is_none(), index(key).unwrap_or(0)));
    entries.into_iter().collect()
}
fn platform(value: &Value) -> Result<Platform> {
    ensure!(value.is_object(), "artifact platform object required");
    let archive_type = value["archiveType"]
        .as_str()
        .context("archive type required")?;
    ensure!(
        matches!(archive_type, "zip" | "tar.gz" | "tgz"),
        "unsupported archive type"
    );
    let asset_name = optional_nonempty(value, "assetName")?;
    let asset_url = optional_nonempty(value, "assetUrl")?;
    let command = optional_nonempty(value, "command")?;
    let sha256 = value
        .get("sha256")
        .map(|v| {
            let raw = required(v)?;
            ensure!(
                raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid digest metadata"
            );
            Ok::<_, anyhow::Error>(raw.to_ascii_lowercase())
        })
        .transpose()?;
    let args = value
        .get("args")
        .map(|v| {
            v.as_array()
                .context("argument array required")?
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(|s| trim(s).to_owned())
                        .context("argument text required")
                })
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?;
    let checksum = value
        .get("checksum")
        .map(|v| {
            ensure!(
                v.is_object() && v["algorithm"] == "sha256",
                "invalid checksum metadata"
            );
            let value = optional_text(&v["value"]).filter(|s| !s.is_empty());
            let asset_name = optional_text(&v["assetName"]).filter(|s| !s.is_empty());
            ensure!(
                value.is_some() != asset_name.is_some(),
                "ambiguous checksum metadata"
            );
            // This is the reference metadata rule, not acquisition's pin verifier.
            Ok::<_, anyhow::Error>(Checksum {
                algorithm: "sha256",
                value,
                asset_name,
            })
        })
        .transpose()?;
    ensure!(
        asset_name.is_some() || asset_url.is_some(),
        "artifact asset metadata required"
    );
    Ok(Platform {
        asset_name,
        asset_url,
        archive_type: archive_type.into(),
        sha256,
        command,
        args,
        checksum,
    })
}
/// Normalize the canonical artifact field only. No source is resolved, fetched,
/// authorized or selected; other manifest domains remain unvalidated.
pub fn artifact(value: Option<&Value>) -> Result<Option<ArtifactMetadata>> {
    let Some(value) = value else { return Ok(None) };
    ensure!(
        serde_json::to_vec(value)?.len() <= super::LIMIT,
        "artifact input limit"
    );
    ensure!(
        value.is_object() && value["kind"] == "archive",
        "artifact archive metadata required"
    );
    let source = &value["source"];
    ensure!(
        source.is_object() && source["type"] == "github-release",
        "artifact source metadata required"
    );
    let source = Source {
        kind: "github-release",
        repo: required(&source["repo"])?.into(),
        channel: optional_text(&source["channel"]),
        tag: optional_text(&source["tag"]),
        service_manifest_asset_url: optional_text(&source["serviceManifestAssetUrl"]),
        api_base_url: optional_text(&source["api_base_url"]),
    };
    let values = value["platforms"]
        .as_object()
        .context("artifact platforms required")?;
    ensure!(!values.is_empty(), "empty artifact platforms");
    let mut platforms = Map::new();
    for (key, value) in entries(values) {
        // Replacing a trimmed key preserves its first insertion position,
        // matching Object.fromEntries; physical alias policy is separate.
        platforms.insert(trim(key).into(), serde_json::to_value(platform(value)?)?);
    }
    let artifact = ArtifactMetadata {
        kind: "archive",
        source,
        platforms: ordered(platforms),
    };
    ensure!(
        serde_json::to_vec(&artifact)?.len() <= super::LIMIT,
        "artifact output limit"
    );
    Ok(Some(artifact))
}
