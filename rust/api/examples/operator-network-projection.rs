//! Controlled-source projection comparison, never a native allocation receipt.
#[allow(dead_code)]
#[path = "../src/operator_network.rs"]
mod operator_network;
#[allow(dead_code)]
#[path = "../src/operator_routes.rs"]
mod operator_routes;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{BufRead, Read},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    id: String,
    manifest: Value,
    running: bool,
    allocated: BTreeMap<String, u16>,
    ordinal: usize,
}
fn main() -> anyhow::Result<()> {
    let input = std::io::stdin();
    let bounded = input.lock().take(1024 * 1024);
    for line in std::io::BufReader::new(bounded).lines() {
        let line = line?;
        anyhow::ensure!(line.len() <= 65536, "fixture input limit");
        let input: Input = serde_json::from_str(&line)?;
        println!(
            "{}",
            json!({"network":operator_network::project(&input.id,&input.manifest,input.running,&input.allocated,input.ordinal),"routes":operator_routes::project(&input.id,&input.manifest,input.running,input.ordinal)})
        );
    }
    Ok(())
}
