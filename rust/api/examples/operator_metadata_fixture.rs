//! Pure projection/codec fixture, not HTTP readiness or runtime admission.
#[path = "../src/operator_mcp.rs"]
mod operator_mcp;
#[path = "../src/operator_security.rs"]
mod operator_security;
use lasso_api::{Query, Role};
use serde_json::{Value, json};
fn main() {
    let mode = std::env::args().nth(1).expect("fixture mode");
    let (rows, profiles) = match mode.as_str() {
        "security-admin" => (
            operator_security::rows(operator_security::Source::PreProvisionedToken(Role::Admin))
                .unwrap(),
            vec![],
        ),
        "security-observer" => (
            operator_security::rows(operator_security::Source::PreProvisionedToken(
                Role::Observer,
            ))
            .unwrap(),
            vec![],
        ),
        "mcp-disabled" => (
            operator_mcp::rows(operator_mcp::Source::PreProvisioned {
                profiles: &[],
                durable_operations: true,
            })
            .unwrap(),
            vec![],
        ),
        "mcp-read" => {
            let p = vec![Role::McpReader];
            (
                operator_mcp::rows(operator_mcp::Source::PreProvisioned {
                    profiles: &p,
                    durable_operations: true,
                })
                .unwrap(),
                p,
            )
        }
        "mcp-guarded" => {
            let p = vec![
                Role::McpReader,
                Role::AuditReader,
                Role::LogReader,
                Role::Lifecycle,
                Role::Configuration,
                Role::RuntimeAdmin,
                Role::Updates,
            ];
            (
                operator_mcp::rows(operator_mcp::Source::PreProvisioned {
                    profiles: &p,
                    durable_operations: true,
                })
                .unwrap(),
                p,
            )
        }
        "unavailable" => {
            assert!(operator_security::rows(operator_security::Source::Unavailable).is_none());
            assert!(operator_mcp::rows(operator_mcp::Source::Unavailable).is_none());
            println!("null");
            return;
        }
        _ => panic!("unknown closed fixture mode"),
    };
    let mut authority = json!({});
    for (method, key) in [
        ("tools/list", "tools"),
        ("resources/list", "resources"),
        ("resources/templates/list", "resourceTemplates"),
    ] {
        let mut names = Vec::<Value>::new();
        for role in &profiles {
            let result = Query {
                epoch: 1,
                revision: 0,
                request_id: "reference-native-descriptor".into(),
                role: *role,
                method: "POST".into(),
                target: "/api/mcp".into(),
                body: json!({"jsonrpc":"2.0","id":1,"method":method,"params":{}}),
                services: vec![],
                audit: vec![],
                digest: String::new(),
                binding: "fixture-only".into(),
            }
            .decide()
            .unwrap();
            assert_eq!(result.status, 200);
            assert!(result.effect.is_none());
            for item in result.result["result"][key].as_array().unwrap() {
                if !names.contains(&item["name"]) {
                    names.push(item["name"].clone());
                }
            }
        }
        authority[key] = json!(names);
    }
    println!(
        "{}",
        json!({"classification":"pure-projector-and-descriptor-comparison","rows":rows,"authority":authority})
    );
}
