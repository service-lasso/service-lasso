//! Pure per-asset report fragments from supplied observations. Never opens an asset.
use super::release_projection::{checksum_entry, direct_checksum, normalized_sha256};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Asset {
    pub platform: String,
    pub asset_name: String,
    pub archive_type: String,
    pub sha256: Option<String>,
    pub checksum_value: Option<String>,
    pub checksum_asset_name: Option<String>,
    pub exists: bool,
    pub actual_sha256: Option<String>,
    pub checksum_files: Vec<ChecksumFile>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChecksumFile {
    pub name: String,
    pub content: String,
}
fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}')
}
fn finding(code: &str, message: String, asset: &str) -> Value {
    json!({"severity":"error","code":code,"message":message,"assetName":asset})
}
struct Resolved {
    source: &'static str,
    expected: Option<String>,
    name: Option<String>,
    finding: Option<Value>,
}
fn resolve(input: &Asset, asset: &str) -> Result<Resolved> {
    if let Some((digest, source)) =
        direct_checksum(input.checksum_value.as_deref(), input.sha256.as_deref())?
    {
        return Ok(Resolved {
            source,
            expected: Some(digest),
            name: None,
            finding: None,
        });
    }
    let named = input
        .checksum_asset_name
        .as_deref()
        .filter(|s| !s.is_empty());
    for name in named.into_iter().chain(["SHA256SUMS.txt", "SHA256SUMS"]) {
        let file = input.checksum_files.iter().find(|file| file.name == name);
        let expected = file
            .map(|file| checksum_entry(&file.content, asset))
            .transpose()?
            .flatten();
        if let Some(digest) = expected {
            return Ok(Resolved {
                source: "release-asset",
                expected: Some(digest),
                name: Some(name.into()),
                finding: None,
            });
        }
        if named == Some(name) {
            let (code, message) = if file.is_none() {
                (
                    "checksum-asset-missing",
                    format!("Checksum asset \"{name}\" is missing."),
                )
            } else {
                (
                    "checksum-entry-missing",
                    format!("Checksum asset \"{name}\" does not contain an entry for \"{asset}\"."),
                )
            };
            return Ok(Resolved {
                source: "release-asset",
                expected: None,
                name: Some(name.into()),
                finding: Some(finding(code, message, asset)),
            });
        }
    }
    Ok(Resolved {
        source: "none",
        expected: None,
        name: None,
        finding: Some(finding(
            "checksum-missing",
            format!("Release asset \"{asset}\" has no verifiable SHA-256 checksum."),
            asset,
        )),
    })
}
pub fn project(input: &Asset) -> Result<Value> {
    ensure!(
        !input.platform.is_empty()
            && input.platform.len() <= 256
            && input.asset_name.len() <= 4096
            && matches!(input.archive_type.as_str(), "zip" | "tar.gz")
            && input
                .checksum_asset_name
                .as_ref()
                .is_none_or(|s| s.len() <= 4096),
        "unsupported asset observation"
    );
    let asset = trim(&input.asset_name);
    ensure!(
        !asset.is_empty(),
        "explicit asset name required; URL naming not qualified"
    );
    ensure!(input.checksum_files.len() <= 8, "checksum file count limit");
    let mut names = std::collections::BTreeSet::new();
    let mut total = 0usize;
    for file in &input.checksum_files {
        ensure!(
            !file.name.is_empty() && file.name.len() <= 4096 && names.insert(&file.name),
            "ambiguous checksum observation"
        );
        ensure!(
            file.content.len() <= 4 * 1024 * 1024 - total,
            "checksum observation limit"
        );
        total += file.content.len();
    }
    ensure!(
        input.exists == input.actual_sha256.is_some(),
        "incomplete asset observation"
    );
    let actual = input
        .actual_sha256
        .as_deref()
        .map(|s| {
            normalized_sha256(Some(s)).ok_or_else(|| anyhow::anyhow!("invalid observed digest"))
        })
        .transpose()?;
    let checksum = resolve(input, asset)?;
    let mut findings = Vec::new();
    if let Some(mut row) = checksum.finding {
        row["platform"] = json!(input.platform);
        findings.push(row);
    }
    let mut status = if checksum.expected.is_some() {
        "missing"
    } else {
        "not-declared"
    };
    let observed = if input.exists && checksum.expected.is_some() {
        status = if actual == checksum.expected {
            "verified"
        } else {
            "mismatch"
        };
        if status == "mismatch" {
            let mut row = finding(
                "checksum-mismatch",
                format!("Release asset \"{asset}\" checksum did not match expected SHA-256."),
                asset,
            );
            row["platform"] = json!(input.platform);
            findings.push(row);
        }
        actual
    } else {
        None
    };
    if !input.exists {
        let mut row = finding(
            "missing-release-asset",
            format!("Release asset \"{asset}\" is missing."),
            asset,
        );
        row["platform"] = json!(input.platform);
        findings.push(row);
    }
    Ok(
        json!({"asset":{"platform":input.platform,"assetName":asset,"archiveType":input.archive_type,
        "status":if input.exists{"present"}else{"missing"},"checksum":{"source":checksum.source,"status":status,
        "assetName":checksum.name,"expectedSha256":checksum.expected,"actualSha256":observed}},"findings":findings}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn input() -> Asset {
        Asset {
            platform: "linux-x64".into(),
            asset_name: "payload".into(),
            archive_type: "zip".into(),
            sha256: None,
            checksum_value: None,
            checksum_asset_name: None,
            exists: false,
            actual_sha256: None,
            checksum_files: vec![],
        }
    }
    #[test]
    fn missing_checksum_precedes_missing_payload_and_observations_are_closed() {
        let mut i = input();
        let v = project(&i).unwrap();
        assert_eq!(v["findings"][0]["code"], "checksum-missing");
        assert_eq!(v["findings"][1]["code"], "missing-release-asset");
        i.actual_sha256 = Some("a".repeat(64));
        assert!(project(&i).is_err());
        i.actual_sha256 = None;
        i.asset_name = " ".into();
        assert!(project(&i).is_err());
    }
    #[test]
    fn named_checksum_failure_does_not_fall_through_to_defaults() {
        let mut i = input();
        i.checksum_asset_name = Some("named".into());
        i.checksum_files.push(ChecksumFile {
            name: "SHA256SUMS".into(),
            content: format!("{} payload", "a".repeat(64)),
        });
        assert_eq!(
            project(&i).unwrap()["findings"][0]["code"],
            "checksum-asset-missing"
        );
        i.checksum_files.push(ChecksumFile {
            name: "named".into(),
            content: String::new(),
        });
        assert_eq!(
            project(&i).unwrap()["findings"][0]["code"],
            "checksum-entry-missing"
        );
    }
}
