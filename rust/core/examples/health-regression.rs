//! Generated history comparisons only. No path or workspace authority.
use anyhow::{Result, ensure};
use lasso_native::health_regression::{service, summarize};
use std::io::Read;
fn main() -> Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin().take(4_194_305).read_to_end(&mut bytes)?;
    let rows =
        lasso_state::decode_bounded_json(&bytes).map_err(|_| anyhow::anyhow!("invalid input"))?;
    let rows = rows
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("array required"))?;
    ensure!(rows.len() <= 256, "scope too large");
    let mut summaries = Vec::new();
    for row in rows {
        let Some([id, history]) = row.as_array().map(Vec::as_slice) else {
            anyhow::bail!("pair required")
        };
        let (Some(id), Some(history)) = (id.as_str(), history.as_str()) else {
            anyhow::bail!("text required")
        };
        summaries.push(service(id, history.as_bytes())?);
    }
    println!("{}", serde_json::to_string(&summarize(summaries)?)?);
    Ok(())
}
