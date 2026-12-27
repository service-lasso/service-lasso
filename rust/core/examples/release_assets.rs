//! Supplied observations only; no native reader, trust or command routing.
use anyhow::{Result, ensure};
use std::io::Read;
fn main() -> Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 4 * 1024 * 1024,
        "asset observation frame limit"
    );
    let input = serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
    println!("{}", lasso_native::release_assets::project(&input)?);
    Ok(())
}
