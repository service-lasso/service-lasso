//! Supplied-fact command projection only; no manifest or asset reader.
use anyhow::{Result, ensure};
use std::io::Read;
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    argv: Vec<String>,
    frame: lasso_native::release_report::Frame,
}
fn main() -> Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 4 * 1024 * 1024,
        "release command request limit"
    );
    let request: Request = serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
    let rendered = lasso_native::release_command::project(&request.argv, request.frame)?;
    let response = serde_json::to_string(
        &serde_json::json!({"projectionOnly":true,"nativeManifestReader":false,"rendered":rendered}),
    )?;
    ensure!(
        response.len() < 4 * 1024 * 1024,
        "release command response limit"
    );
    println!("{response}");
    Ok(())
}
