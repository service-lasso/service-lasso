use anyhow::{Result, ensure};
use serde_json::Value;
use std::io::{Read, stdin};
fn main() -> Result<()> {
    let mut bytes = Vec::new();
    stdin().take(1048577).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 1048576, "input too large");
    let input: Vec<Value> = serde_json::from_slice(&bytes)?;
    let output = input
        .iter()
        .map(|m| Ok(lasso_native::endpoints::allocate(m)?.variables))
        .collect::<Result<Vec<_>>>()?;
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
