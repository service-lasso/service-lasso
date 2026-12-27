//! Supplied-observation projection wrapper, never a native verification receipt.
use anyhow::{Result, ensure};
use std::io::Read;
fn main() -> Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 4 * 1024 * 1024,
        "release projection frame limit"
    );
    let frame = serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
    let response = serde_json::to_string(
        &serde_json::json!({"projectionOnly":true,"report":lasso_native::release_report::project(frame)?}),
    )?;
    ensure!(response.len() < 4 * 1024 * 1024, "release response limit");
    println!("{response}");
    Ok(())
}
