//! Pure qualification only. This provides no registry reader or HTTP admission.
#[path = "../src/operator_instances.rs"]
mod operator_instances;
use std::io::{Read, Write};
fn run() -> anyhow::Result<()> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Frame {
        records: Vec<serde_json::Value>,
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() <= 4 * 1024 * 1024, "instance frame limit");
    let frame: Frame = serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
    let rows = operator_instances::project_classified(frame.records)?;
    let mut out = serde_json::to_vec(
        &serde_json::json!({"projectionOnly":true,"registryAuthority":false,"rows":rows}),
    )?;
    out.push(b'\n');
    anyhow::ensure!(out.len() <= 4 * 1024 * 1024, "instance response limit");
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(&out)?;
    stdout.flush()?;
    Ok(())
}
fn main() -> std::process::ExitCode {
    if run().is_ok() {
        return std::process::ExitCode::SUCCESS;
    }
    let _ = std::io::stderr().write_all(b"instance projection unavailable\n");
    std::process::ExitCode::from(2)
}
