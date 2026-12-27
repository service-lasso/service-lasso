//! Generated Linux/macOS held asset observations only; reference-normalized manifest required.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "release_observations/reader.rs"]
mod reader;
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run() -> anyhow::Result<()> {
    use std::io::Read;
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Request {
        manifest_path: String,
        assets_root: String,
        release_version: Option<String>,
        manifest: lasso_native::release_report::Manifest,
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() <= 4 * 1024 * 1024, "observation request limit");
    let request: Request = serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
    anyhow::ensure!(
        request.manifest_path.len() <= 4096
            && std::path::Path::new(&request.manifest_path).is_absolute()
            && !request.manifest.id.is_empty()
            && request.manifest.id.len() <= 256
            && request
                .manifest
                .version
                .as_ref()
                .is_none_or(|s| s.len() <= 4096)
            && request
                .release_version
                .as_ref()
                .is_none_or(|s| s.len() <= 4096),
        "metadata envelope limit"
    );
    if let Some(artifact) = &request.manifest.artifact {
        anyhow::ensure!(
            !artifact.source_repo.is_empty()
                && artifact.source_repo.len() <= 4096
                && artifact.tag.as_ref().is_none_or(|s| s.len() <= 4096)
                && !artifact.platforms.is_empty()
                && artifact.platforms.len() <= 32,
            "metadata envelope limit"
        );
        for platform in &artifact.platforms {
            anyhow::ensure!(
                !platform.platform.is_empty()
                    && platform.platform.len() <= 256
                    && matches!(platform.archive_type.as_str(), "zip" | "tar.gz")
                    && [
                        platform.asset_name.as_deref(),
                        platform.asset_url.as_deref(),
                        platform.sha256.as_deref(),
                        platform.checksum_value.as_deref(),
                        platform.checksum_asset_name.as_deref()
                    ]
                    .into_iter()
                    .flatten()
                    .all(|s| s.len() <= 4096),
                "metadata envelope limit"
            );
        }
    }
    let mut held = reader::Reader::open(std::path::Path::new(&request.assets_root))?;
    let (service_json_exists, observations) = held.observations(&request.manifest)?;
    let report = lasso_native::release_report::project(lasso_native::release_report::Frame {
        manifest_path: request.manifest_path,
        assets_root: request.assets_root,
        release_version: request.release_version,
        manifest: request.manifest,
        service_json_exists,
        observations,
    })?;
    let response = serde_json::to_string(
        &serde_json::json!({"projectionOnly":true,"generatedFileObservations":true,"nativeManifestReader":false,"releaseAuthority":false,"report":report}),
    )?;
    anyhow::ensure!(
        response.len() < 4 * 1024 * 1024,
        "observation response limit"
    );
    held.verify()?;
    println!("{response}");
    Ok(())
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> anyhow::Result<()> {
    run()
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("Linux/macOS qualification only")
}
