//! Explicit read-only public source acceptance. Never registers or runs content.
use lasso_native::packages::index;
use serde_json::json;
fn main() -> anyhow::Result<()> {
    let entries = index()?;
    let args: Vec<_> = std::env::args().skip(1).collect();
    anyhow::ensure!(args.len() <= 1, "expected optional package ID");
    if let Some(id) = args.first() {
        let entry = entries
            .iter()
            .find(|e| e.package == *id)
            .ok_or_else(|| anyhow::anyhow!("unknown package"))?;
        let selected = entry.resolve()?;
        let raw = selected
            .package
            .read("service.json")
            .map_err(|_| anyhow::anyhow!("manifest unavailable"))?;
        let doc = lasso_state::decode_bounded_json(&raw)?;
        let keys: Vec<_> = doc.as_object().unwrap().keys().collect();
        println!(
            "{}",
            json!({"manifestFields":keys,"selection":selected.selection,"files":selected.package.files().count(),"registered":false})
        );
    } else {
        println!(
            "{}",
            json!({"approved":entries.iter().map(|p|&p.package).collect::<Vec<_>>(),"registered":false})
        );
    }
    Ok(())
}
