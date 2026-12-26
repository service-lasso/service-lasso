//! Counter compatibility fixture using the exact production module, no HTTP seed.
#[allow(dead_code)]
#[path = "../src/runtime/inbox.rs"]
mod inbox;
use std::io::Read;
fn main() -> anyhow::Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() <= 4 * 1024 * 1024, "fixture quota");
    let cases = lasso_state::decode_bounded_json(&bytes)?;
    let cases = cases
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("fixture array required"))?;
    anyhow::ensure!(cases.len() <= 128, "fixture count");
    let rows: Vec<_> = cases
        .iter()
        .map(|v| match inbox::Source::load(Some(v.clone())).counts() {
            Ok(counts) => serde_json::json!({"ok":true,"value":counts}),
            Err(_) => serde_json::json!({"ok":false}),
        })
        .collect();
    println!("{}", serde_json::to_string(&rows)?);
    Ok(())
}
