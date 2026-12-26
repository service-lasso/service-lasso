//! Development-only JSON harness; native library has no JavaScript dependency.
use lasso_operator_logs::*;
use std::io::{self, Read};
fn main() {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let query: Vec<(String, String)> = serde_json::from_value(v["query"].clone()).unwrap();
    let bytes = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        v["bytes"].as_str().unwrap(),
    )
    .unwrap();
    let s = Selection {
        service_id: v["serviceId"].as_str().unwrap(),
        run_id: v["runId"].as_str(),
        generation_id: v["generationId"].as_str().unwrap(),
        service_root: v["serviceRoot"].as_str().unwrap(),
        workspace_root: v["workspaceRoot"].as_str(),
        query: &query,
        now_ms: v["nowMs"].as_i64().unwrap(),
    };
    let c = CapturedWindow {
        bytes: &bytes,
        file_size: v["fileSize"].as_u64().unwrap(),
        offset: v["offset"].as_u64().unwrap(),
        source_identity: v["sourceIdentity"].as_str().unwrap(),
    };
    let result = match build_page(&s, &c) {
        Ok(page) => serde_json::to_value(page).unwrap(),
        Err(error) => serde_json::json!({"error":error}),
    };
    println!("{}", result);
}
