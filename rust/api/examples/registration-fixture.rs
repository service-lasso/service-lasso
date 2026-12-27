//! Isolated acceptance only. Substitute only the fixed release transport,
//! preserving every production grant, manifest check and publication step.
#[allow(dead_code)]
#[path = "../src/bin/lasso-gateway.rs"]
mod gateway;
use lasso_native::runtime::{RegistrationResult, registration::Selection};
const DATA: &[u8] = include_bytes!("registration-fixture.json");
fn fixture(s: &Selection) -> RegistrationResult {
    if s.expected_commit != "b".repeat(40)
        || s.repo != "service-lasso/lasso-node"
        || s.tag != "v1.0.0"
    {
        return Err("fixture selection unavailable".into());
    }
    s.verify(DATA)?;
    Ok(DATA.to_vec())
}
fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(std::path::PathBuf::from)
        .collect();
    anyhow::ensure!(
        args.len() == 4 && args[0].is_absolute(),
        "fixture workspace required"
    );
    let parent = args[0].parent().unwrap();
    anyhow::ensure!(
        args[0] == parent.join("work")
            && args[1] == parent.join("catalog")
            && std::fs::read(parent.join("REGISTRATION-HTTP-FIXTURE"))? == b"fixture-v1\n",
        "disposable fixture required"
    );
    gateway::serve(fixture, gateway::live_catalog)
}
