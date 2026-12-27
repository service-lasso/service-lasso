//! Supplied terminal registry only. Never reads a home, workspace or process.
#[path = "../src/instance_registry_metadata.rs"]
mod instance_registry_metadata;
#[path = "../src/operator_instances.rs"]
mod operator_instances;
use std::io::{Read, Write};
fn run() -> anyhow::Result<()> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Frame {
        registry: serde_json::Value,
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() <= 4 * 1024 * 1024, "registry frame limit");
    let frame: Frame = serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
    let rows = operator_instances::project_classified(instance_registry_metadata::terminal_facts(
        frame.registry,
    )?)?;
    let mut output = serde_json::to_vec(&serde_json::json!({"rows":rows,
        "projectionOnly":true,"registryAuthority":false,"registryReader":false,
        "processInspection":false,"nativeHttp":false,"connectionSelected":false}))?;
    output.push(b'\n');
    anyhow::ensure!(output.len() <= 4 * 1024 * 1024, "registry response limit");
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(&output)?;
    stdout.flush()?;
    Ok(())
}
fn main() -> std::process::ExitCode {
    if run().is_ok() {
        return std::process::ExitCode::SUCCESS;
    }
    let _ = std::io::stderr().write_all(b"terminal registry unavailable\n");
    std::process::ExitCode::from(2)
}
