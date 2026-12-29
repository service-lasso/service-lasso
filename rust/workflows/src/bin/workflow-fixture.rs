//! Test-only transport: reads one JSON request; no filesystem or execution authority.
use serde_json::{Value, json};
use std::io::{self, Read};
fn main() {
    let mut input = String::new();
    io::stdin()
        .take(8 * 1024 * 1024 + 1)
        .read_to_string(&mut input)
        .unwrap();
    let output = if input.len() > 8 * 1024 * 1024 {
        json!({"error":"input_limit"})
    } else {
        match serde_json::from_str::<Value>(&input) {
            Ok(v) => match v["operation"].as_str() {
                Some("calendar") => {
                    json!({"admitted":lasso_workflows::calendar::validate(v["cron"].as_str().unwrap_or(""),"UTC").is_ok()})
                }
                Some("registry") => match v["services"].as_array() {
                    Some(services) => serde_json::to_value(lasso_workflows::build_registry(
                        services,
                        v["generatedAt"]
                            .as_str()
                            .unwrap_or("2000-01-01T00:00:00.000Z"),
                    ))
                    .unwrap(),
                    None => json!({"Err":{"code":"invalid_workflow"}}),
                },
                Some("plan") => serde_json::to_value(lasso_workflows::plan_action(
                    &v["service"],
                    v["actionId"].as_str().unwrap_or(""),
                    &v["parameters"],
                ))
                .unwrap(),
                _ => json!({"Err":{"code":"unsupported_operation"}}),
            },
            Err(_) => json!({"Err":{"code":"invalid_json"}}),
        }
    };
    println!("{output}");
}
