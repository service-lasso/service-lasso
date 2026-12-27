use std::io::{Read, Write};
fn main() -> anyhow::Result<()> {
    let mut input = Vec::new();
    std::io::stdin().take(1048577).read_to_end(&mut input)?;
    anyhow::ensure!(input.len() <= 1048576, "metadata too large");
    let facts =
        serde_json::from_slice(&input).map_err(|_| anyhow::anyhow!("invalid preview metadata"))?;
    let (data, text) = lasso_native::diagnostics_preview::preview(facts)?;
    let mut bytes = serde_json::to_vec(&serde_json::json!({"json":data,"text":text}))?;
    bytes.push(b'\n');
    anyhow::ensure!(bytes.len() <= 1048576, "encoded preview exceeds limit");
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(&bytes)?;
    stdout.flush()?;
    Ok(())
}
