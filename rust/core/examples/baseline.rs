//! Differential fixture for read-only decisions, never a runtime entry point.
use lasso_native::{
    baseline::{Observation, checkout},
    manifest::Inventory,
};
use std::{env, path::Path};
fn main() -> anyhow::Result<()> {
    let root = env::args_os().nth(1).expect("services root");
    let inventory = Inventory::load(Path::new(&root))?;
    let states: Vec<(Observation, bool)> = serde_json::from_reader(std::io::stdin())?;
    let rows = checkout(&inventory)?
        .iter()
        .map(|entry| {
            (
                entry.id,
                states
                    .iter()
                    .map(|(s, b)| entry.next(s, *b))
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Vec<_>>();
    println!("{}", serde_json::to_string(&rows)?);
    Ok(())
}
