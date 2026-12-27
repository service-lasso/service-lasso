//! Generated Linux raw-manifest release composition only; no installed authority.
#[cfg(target_os = "linux")]
#[path = "manifest_normalization/composed.rs"]
mod composed;
#[cfg(target_os = "linux")]
#[path = "release_observations/reader.rs"]
mod reader;
#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    use anyhow::{Context, ensure};
    use lasso_native::release_report::{Artifact, Frame, Manifest, Platform};
    use serde_json::Value;
    use std::{
        io::Read,
        path::{Component, Path, PathBuf},
    };
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        argv: Vec<String>,
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 4 * 1024 * 1024,
        "release reader request limit"
    );
    let request: Request = serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
    let options = lasso_native::release_command::parse(&request.argv)?;
    for value in [options.manifest_path, options.assets_root] {
        let p = Path::new(value);
        ensure!(
            p.is_absolute()
                && !p
                    .components()
                    .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
                && p.components().collect::<PathBuf>().as_os_str() == p.as_os_str(),
            "normalized absolute release path required"
        );
    }
    let manifest_path = Path::new(options.manifest_path);
    let parent = manifest_path.parent().context("manifest parent required")?;
    let name = manifest_path
        .file_name()
        .and_then(|n| n.to_str())
        .context("manifest leaf required")?;
    let mut source = reader::Reader::open(parent)?;
    let raw = lasso_native::manifest_normalization::decode_manifest(
        source
            .text(name, 4 * 1024 * 1024)?
            .context("missing held manifest")?
            .as_bytes(),
    )?;
    let normalized: Value = serde_json::from_str(&composed::projection(&raw)?)?;
    let artifact = if let Some(artifact) = normalized.get("artifact") {
        let platforms = artifact["platforms"]
            .as_object()
            .context("normalized platforms required")?;
        ensure!(
            !platforms.is_empty() && platforms.len() <= 32,
            "release platform limit"
        );
        Some(Artifact {
            source_repo: artifact["source"]["repo"]
                .as_str()
                .context("normalized repository required")?
                .into(),
            tag: artifact["source"]["tag"].as_str().map(str::to_owned),
            platforms: platforms
                .iter()
                .map(|(platform, p)| {
                    Ok(Platform {
                        platform: platform.clone(),
                        archive_type: p["archiveType"]
                            .as_str()
                            .context("normalized archive required")?
                            .into(),
                        asset_name: p["assetName"].as_str().map(str::to_owned),
                        asset_url: p["assetUrl"].as_str().map(str::to_owned),
                        sha256: p["sha256"].as_str().map(str::to_owned),
                        checksum_value: p["checksum"]["value"].as_str().map(str::to_owned),
                        checksum_asset_name: p["checksum"]["assetName"].as_str().map(str::to_owned),
                    })
                })
                .collect::<anyhow::Result<_>>()?,
        })
    } else {
        None
    };
    let manifest = Manifest {
        id: normalized["id"]
            .as_str()
            .context("normalized id required")?
            .into(),
        version: normalized["version"].as_str().map(str::to_owned),
        artifact,
    };
    let mut assets = reader::Reader::open(Path::new(options.assets_root))?;
    let (service_json_exists, observations) = assets.observations(&manifest)?;
    let rendered = lasso_native::release_command::project(
        &request.argv,
        Frame {
            manifest_path: options.manifest_path.into(),
            assets_root: options.assets_root.into(),
            release_version: options.release_version.map(str::to_owned),
            manifest,
            service_json_exists,
            observations,
        },
    )?;
    let response = serde_json::to_string(
        &serde_json::json!({"projectionOnly":true,"generatedRawManifestReader":true,"releaseAuthority":false,"installedRouting":false,"rendered":rendered}),
    )?;
    ensure!(
        response.len() < 4 * 1024 * 1024,
        "release reader response limit"
    );
    source.verify()?;
    assets.verify()?;
    println!("{response}");
    Ok(())
}
#[cfg(not(target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("Linux qualification only")
}
