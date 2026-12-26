use lasso_api::action_forms::build;
use serde_json::{Value as V, json};
fn main() -> anyhow::Result<()> {
    let cases: Vec<V> = serde_json::from_reader(std::io::stdin())?;
    let output: Vec<_> = cases
        .iter()
        .map(|item| {
            build(&item["manifest"], "rev", item["setup"] == true, |id| {
                item["grants"][id].clone()
            })
            .unwrap_or_else(|code| json!({"error":code}))
        })
        .collect();
    serde_json::to_writer(std::io::stdout(), &output)?;
    Ok(())
}
