//! Generated Linux read-only comparison, never Runtime/Inventory admission.
#[cfg(target_os = "linux")]
#[path = "manifest_normalization/composed.rs"]
mod composed;
#[cfg(target_os = "linux")]
#[path = "manifest_discovery/qualification.rs"]
mod qualification;
#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    anyhow::ensure!(args.len() == 1, "one generated root required");
    let rows = qualification::capture_catalog(std::path::Path::new(&args[0]))?.rows;
    println!("{}", composed::render(&serde_json::Value::Array(rows))?);
    Ok(())
}
#[cfg(not(target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("Linux qualification only")
}
