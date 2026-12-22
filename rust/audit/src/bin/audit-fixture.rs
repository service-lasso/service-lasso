//! Test bridge: JSON on stdin, JSON on stdout. No filesystem access.
use std::io::{self, Read};
fn main() {
    let mut input = String::new();
    io::stdin()
        .take((lasso_audit::MAX_BYTES * 2) as u64)
        .read_to_string(&mut input)
        .unwrap();
    let request: serde_json::Value = serde_json::from_str(&input).unwrap();
    let existing = request["existing"].as_str().unwrap();
    let result = if let Some(event) = request.get("event") {
        lasso_audit::plan_append(existing, event.clone())
            .map(|p| serde_json::json!({"event":p.event,"line":p.line}))
    } else {
        lasso_audit::verify_jsonl(existing).map(|events| serde_json::json!({"events":events}))
    };
    match result {
        Ok(value) => println!("{value}"),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
