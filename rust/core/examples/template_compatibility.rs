//! Bounded pure comparison fixture. No launcher command or runtime authority.
use anyhow::{Result, ensure};
use std::io::Read;
fn main() -> Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 4 * 1024 * 1024, "template input limit");
    let request = serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
    println!("{}", lasso_native::template::report(&request)?);
    Ok(())
}
