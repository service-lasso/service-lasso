//! Supplied metadata only; no URL fetching, file reader or command routing.
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::io::Read;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    name: Option<String>,
    location: Option<String>,
}
fn main() -> Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin().take(16385).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 16384, "release name frame limit");
    let request: Request = serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
    println!(
        "{}",
        serde_json::to_string(&lasso_native::release_names::report_name(
            request.name.as_deref(),
            request.location.as_deref()
        )?)?
    );
    Ok(())
}
