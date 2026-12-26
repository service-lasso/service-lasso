//! Generated conformance input only. No access to a workspace or network.
use lasso_api::config_patch::{draft, form};
use serde_json::{Value, json};
fn main() {
    let cases: Vec<Value> = serde_json::from_reader(std::io::stdin()).unwrap();
    let results: Vec<_> = cases
        .iter()
        .map(|case| {
            let manifest = &case["manifest"];
            let result = match draft(manifest, &case["body"]) {
                Ok(m) => json!({"manifest":m}),
                Err(code) => json!({"error":code}),
            };
            json!({"result":result,"form":form(manifest,"rev","epoch",case["edit"]==true)})
        })
        .collect();
    println!("{}", json!(results));
}
