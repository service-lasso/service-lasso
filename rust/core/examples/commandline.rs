//! Test-only stdin projection; never executes the input.
use anyhow::{Result, ensure};
use serde_json::Value;
use std::io::{Read, stdin};
fn main() -> Result<()> {
    let mut bytes = Vec::new();
    stdin().take(1048577).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 1048576, "input too large");
    let cases: Vec<(Value, String)> = serde_json::from_slice(&bytes)?;
    let mut answers = Vec::new();
    for (manifest, platform) in cases {
        let selected = lasso_native::commandline::select(&manifest, &platform)?;
        answers.push(selected.map(lasso_native::commandline::parse).transpose()?);
    }
    println!("{}", serde_json::to_string(&answers)?);
    Ok(())
}
