//! Linux generated fixture only. Never an account-home or live instance reader.
#[cfg(target_os = "linux")]
#[path = "../src/instance_registry_metadata.rs"]
mod instance_registry_metadata;
#[cfg(target_os = "linux")]
#[path = "../src/operator_instances.rs"]
mod operator_instances;
#[cfg(target_os = "linux")]
#[path = "instance_fixture/source.rs"]
mod source;
#[cfg(target_os = "linux")]
fn run() -> anyhow::Result<()> {
    use std::{io::Write, path::Path};
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    anyhow::ensure!(
        args.len() == 2 && args[0] == "--generated-fixture",
        "fixture arguments"
    );
    let source = source::Fixture::capture(Path::new(&args[1]))?;
    let registry = lasso_state::decode_bounded_json(source.bytes())?;
    anyhow::ensure!(
        registry.get("version").and_then(serde_json::Value::as_u64) == Some(1)
            && registry
                .get("instances")
                .is_some_and(serde_json::Value::is_array),
        "fixture document format"
    );
    let rows = operator_instances::project_classified(instance_registry_metadata::terminal_facts(
        registry,
    )?)?;
    let mut bytes =
        serde_json::to_vec(&serde_json::json!({"rows":rows,"generatedFixtureOnly":true,
        "registryAuthority":false,"liveRegistryReader":false,"processInspection":false,
        "nativeHttp":false,"connectionSelected":false}))?;
    bytes.push(b'\n');
    anyhow::ensure!(bytes.len() <= 4 * 1024 * 1024, "fixture output limit");
    source.verify()?;
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(&bytes)?;
    stdout.flush()?;
    Ok(())
}
fn main() -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    if run().is_ok() {
        return std::process::ExitCode::SUCCESS;
    }
    eprintln!("generated instance fixture unavailable");
    std::process::ExitCode::from(2)
}
