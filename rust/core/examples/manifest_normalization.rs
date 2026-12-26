//! Bounded metadata-only qualification process, not manifest/discovery admission.
use anyhow::{Result, ensure};
use std::io::Read;
fn run() -> Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 4 * 1024 * 1024, "input limit");
    let value = lasso_state::decode_bounded_json(&bytes)?;
    let header = lasso_native::manifest_normalization::header(&value)?;
    println!("{}", serde_json::to_string(&header)?);
    Ok(())
}
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => {
            eprintln!("metadata normalization refused");
            std::process::ExitCode::FAILURE
        }
    }
}
