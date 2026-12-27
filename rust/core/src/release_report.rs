//! Canonical report projection from supplied metadata/facts, never native verification authority.
use super::release_assets::{Asset, ChecksumFile};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Frame {
    pub manifest_path: String,
    pub assets_root: String,
    pub release_version: Option<String>,
    pub service_json_exists: bool,
    pub manifest: Manifest,
    pub observations: Vec<Observation>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub version: Option<String>,
    pub artifact: Option<Artifact>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Artifact {
    pub source_repo: String,
    pub tag: Option<String>,
    pub platforms: Vec<Platform>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Platform {
    pub platform: String,
    pub archive_type: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub sha256: Option<String>,
    pub checksum_value: Option<String>,
    pub checksum_asset_name: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Observation {
    pub platform: String,
    pub asset_name: Option<String>,
    pub exists: bool,
    pub actual_sha256: Option<String>,
    pub checksum_files: Vec<ChecksumFile>,
}
fn optional(value: Option<&str>) -> Option<&str> {
    value
        .map(|s| s.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}'))
        .filter(|s| !s.is_empty())
}
fn field(value: &str) -> bool {
    value.len() <= 4096
}
fn report_path(value: &str) -> bool {
    let path = std::path::Path::new(value);
    field(value)
        && path.is_absolute()
        && !path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        && path
            .components()
            .collect::<std::path::PathBuf>()
            .as_os_str()
            == path.as_os_str()
}
pub fn project(frame: Frame) -> Result<Value> {
    ensure!(
        report_path(&frame.manifest_path) && report_path(&frame.assets_root),
        "normalized absolute report fields required"
    );
    ensure!(
        !frame.manifest.id.is_empty()
            && frame.manifest.id.len() <= 256
            && frame.manifest.version.as_deref().is_none_or(field)
            && frame.release_version.as_deref().is_none_or(field),
        "release metadata limit"
    );
    ensure!(frame.observations.len() <= 32, "platform observation limit");
    let mut total = 0usize;
    let mut observations = std::collections::BTreeMap::new();
    for observation in frame.observations {
        ensure!(
            !observation.platform.is_empty()
                && observation.platform.len() <= 256
                && observation.asset_name.as_deref().is_none_or(field)
                && observation.checksum_files.len() <= 8,
            "platform observation limit"
        );
        for file in &observation.checksum_files {
            ensure!(
                file.content.len() <= 4 * 1024 * 1024 - total,
                "aggregate observation limit"
            );
            total += file.content.len();
        }
        ensure!(
            observations
                .insert(observation.platform.clone(), observation)
                .is_none(),
            "duplicate platform observation"
        );
    }
    let release = optional(frame.release_version.as_deref());
    let Some(artifact) = frame.manifest.artifact else {
        ensure!(observations.is_empty(), "unexpected asset observations");
        return Ok(
            json!({"ok":false,"status":"blocked","manifestPath":frame.manifest_path,"assetsRoot":frame.assets_root,"releaseVersion":release,
   "service":{"id":null,"version":null,"sourceRepo":null,"releaseTag":null},
   "summary":{"errors":1,"warnings":0,"platforms":0,"expectedAssets":0,"presentAssets":0,"checksumsVerified":0},"assets":[],
   "findings":[{"severity":"error","code":"missing-release-artifact-metadata","message":"service.json must include archive artifact metadata for release verification."}]}),
        );
    };
    ensure!(
        !artifact.source_repo.is_empty()
            && field(&artifact.source_repo)
            && artifact.tag.as_deref().is_none_or(field)
            && !artifact.platforms.is_empty()
            && artifact.platforms.len() <= 32
            && artifact.platforms.len() == observations.len(),
        "inconsistent release metadata"
    );
    let mut findings = super::release_projection::metadata_findings(
        frame.manifest.version.as_deref(),
        artifact.tag.as_deref(),
        frame.release_version.as_deref(),
    )?;
    if !frame.service_json_exists {
        findings.push(json!({"severity":"error","code":"missing-service-json-asset","message":"Release asset set must include service.json.","assetName":"service.json"}));
    }
    let mut assets = Vec::new();
    for platform in &artifact.platforms {
        ensure!(
            !platform.platform.is_empty()
                && platform.platform.len() <= 256
                && [
                    platform.asset_name.as_deref(),
                    platform.asset_url.as_deref(),
                    platform.sha256.as_deref(),
                    platform.checksum_value.as_deref(),
                    platform.checksum_asset_name.as_deref()
                ]
                .into_iter()
                .flatten()
                .all(field),
            "platform metadata limit"
        );
        let observation = observations
            .remove(&platform.platform)
            .ok_or_else(|| anyhow::anyhow!("missing or duplicate platform observation"))?;
        ensure!(
            matches!(platform.archive_type.as_str(), "zip" | "tar.gz"),
            "unsupported archive metadata"
        );
        if let Some(name) = super::release_names::report_name(
            platform.asset_name.as_deref(),
            platform.asset_url.as_deref(),
        )? {
            ensure!(
                observation.asset_name.as_deref() == Some(name.as_str()),
                "asset observation name mismatch"
            );
            let result = super::release_assets::project(&Asset {
                platform: platform.platform.clone(),
                asset_name: name,
                archive_type: platform.archive_type.clone(),
                sha256: platform.sha256.clone(),
                checksum_value: platform.checksum_value.clone(),
                checksum_asset_name: platform.checksum_asset_name.clone(),
                exists: observation.exists,
                actual_sha256: observation.actual_sha256,
                checksum_files: observation.checksum_files,
            })?;
            assets.push(result["asset"].clone());
            findings.extend(result["findings"].as_array().unwrap().iter().cloned());
        } else {
            ensure!(
                !observation.exists
                    && observation.asset_name.is_none()
                    && observation.actual_sha256.is_none()
                    && observation.checksum_files.is_empty(),
                "unselected asset observation"
            );
            assets.push(json!({"platform":platform.platform,"assetName":null,"archiveType":platform.archive_type,"status":"missing", "checksum":{"source":"none","status":"not-declared","assetName":null,"expectedSha256":null,"actualSha256":null}}));
            findings.push(json!({"severity":"error","code":"missing-asset-name","message":format!("Platform \"{}\" does not declare an asset name or asset URL.",platform.platform),"platform":platform.platform}));
        }
    }
    ensure!(observations.is_empty(), "unexpected platform observation");
    let errors = findings.iter().filter(|f| f["severity"] == "error").count();
    let result = json!({"ok":errors==0,"status":if errors==0{"verified"}else{"blocked"},"manifestPath":frame.manifest_path,"assetsRoot":frame.assets_root,
  "releaseVersion":release.or_else(||optional(artifact.tag.as_deref())),
  "service":{"id":frame.manifest.id,"version":optional(frame.manifest.version.as_deref()),"sourceRepo":artifact.source_repo,"releaseTag":optional(artifact.tag.as_deref())},
  "summary":{"errors":errors,"warnings":0,"platforms":artifact.platforms.len(),"expectedAssets":assets.len(),
    "presentAssets":assets.iter().filter(|a|a["status"]=="present").count(),"checksumsVerified":assets.iter().filter(|a|a["checksum"]["status"]=="verified").count()},
  "assets":assets,"findings":findings});
    ensure!(
        serde_json::to_vec(&result)?.len() <= 4 * 1024 * 1024,
        "release report output limit"
    );
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn frame() -> Frame {
        Frame {
            manifest_path: std::env::current_dir()
                .unwrap()
                .join("service.json")
                .to_string_lossy()
                .into(),
            assets_root: std::env::current_dir().unwrap().to_string_lossy().into(),
            release_version: None,
            service_json_exists: false,
            manifest: Manifest {
                id: "service".into(),
                version: None,
                artifact: None,
            },
            observations: vec![],
        }
    }
    #[test]
    fn absent_artifact_is_a_projection_not_invalid_manifest_synthesis() {
        let v = project(frame()).unwrap();
        assert_eq!(
            v["findings"][0]["code"],
            "missing-release-artifact-metadata"
        );
        assert_eq!(v["service"]["id"], Value::Null);
    }
    #[test]
    fn extra_or_unresolved_report_facts_refuse() {
        let mut f = frame();
        f.observations.push(Observation {
            platform: "linux-x64".into(),
            asset_name: None,
            exists: false,
            actual_sha256: None,
            checksum_files: vec![],
        });
        assert!(project(f).is_err());
        let mut f = frame();
        f.manifest_path = "relative/service.json".into();
        assert!(project(f).is_err());
    }
}
