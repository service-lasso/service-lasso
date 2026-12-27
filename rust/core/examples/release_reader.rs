//! Generated Linux/macOS raw-manifest release composition only; no installed authority.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "manifest_normalization/composed.rs"]
mod composed;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "release_reader/qualification.rs"]
mod qualification;
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> anyhow::Result<()> {
    use anyhow::ensure;
    use std::io::Read;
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
    let held = qualification::capture(&request.argv)?;
    let response = serde_json::to_string(
        &serde_json::json!({"projectionOnly":true,"generatedRawManifestReader":true,"releaseAuthority":false,"installedRouting":false,"rendered":&held.rendered}),
    )?;
    ensure!(
        response.len() < 4 * 1024 * 1024,
        "release reader response limit"
    );
    held.verify()?;
    println!("{response}");
    Ok(())
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("Linux/macOS qualification only")
}
