use anyhow::{Result, ensure};
use lasso_native::diagnostics::{excerpt, redact};
use std::io::Read;
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    value: serde_json::Value,
    log: String,
}
fn main() -> Result<()> {
    let mut buf = Vec::new();
    std::io::stdin().take(1048577).read_to_end(&mut buf)?;
    ensure!(buf.len() <= 1048576, "input too large");
    let input: Input =
        serde_json::from_slice(&buf).map_err(|_| anyhow::anyhow!("invalid diagnostics input"))?;
    let value = redact(&input.value)?;
    let log = excerpt(&input.log)?;
    serde_json::to_writer(
        std::io::stdout(),
        &serde_json::json!({"value":value,"log":log}),
    )?;
    Ok(())
}
