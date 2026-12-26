#[path = "../src/operator_mcp.rs"]
mod operator_mcp;
#[path = "../src/operator_security.rs"]
mod operator_security;
use lasso_api::Role;
use serde_json::json;
#[test]
fn security_requires_explicit_enrolled_native_token_authority() {
    use operator_security::Source;
    assert!(operator_security::rows(Source::Unavailable).is_none());
    for role in [Role::Anonymous, Role::McpReader, Role::Configuration] {
        assert!(operator_security::rows(Source::PreProvisionedToken(role)).is_none());
    }
    let admin = operator_security::rows(Source::PreProvisionedToken(Role::Admin)).unwrap();
    let observer = operator_security::rows(Source::PreProvisionedToken(Role::Observer)).unwrap();
    assert_eq!(admin.len(), 32);
    assert_eq!(admin[1]["permissions"].as_array().unwrap().len(), 20);
    assert_eq!(observer[1]["permissions"], json!(["workspace:read"]));
    assert_eq!(admin[0]["firstRunPending"], false);
    assert_eq!(admin[0]["ssoEnabled"], false);
    assert_eq!(admin.iter().filter(|r| r["kind"] == "provider").count(), 0);
    let encoded = serde_json::to_string(&admin).unwrap();
    assert!(!encoded.contains("actorId"));
    assert!(!encoded.contains("local-admin-token"));
}
#[test]
fn mcp_tracks_only_actual_enrolled_descriptor_profiles() {
    use operator_mcp::Source;
    assert!(operator_mcp::rows(Source::Unavailable).is_none());
    let disabled = operator_mcp::rows(Source::PreProvisioned {
        profiles: &[],
        durable_operations: true,
    })
    .unwrap();
    assert_eq!(
        disabled,
        vec![
            json!({"kind":"status","rowId":"mcp-status","mode":"disabled","enabled":false,"guardedToolsAvailable":false,"durableOperationsAvailable":false})
        ]
    );
    for profiles in [
        &[Role::Admin][..],
        &[Role::McpReader, Role::McpReader][..],
        &[Role::Lifecycle][..],
    ] {
        assert!(
            operator_mcp::rows(Source::PreProvisioned {
                profiles,
                durable_operations: false
            })
            .is_none()
        );
    }
    let read = operator_mcp::rows(Source::PreProvisioned {
        profiles: &[Role::McpReader],
        durable_operations: true,
    })
    .unwrap();
    assert_eq!(read.len(), 26);
    assert_eq!(read[0]["mode"], "read-only");
    assert_eq!(read[0]["guardedToolsAvailable"], false);
    let all = [
        Role::McpReader,
        Role::AuditReader,
        Role::LogReader,
        Role::Lifecycle,
        Role::Configuration,
        Role::RuntimeAdmin,
        Role::Updates,
    ];
    let guarded = operator_mcp::rows(Source::PreProvisioned {
        profiles: &all,
        durable_operations: true,
    })
    .unwrap();
    assert_eq!(guarded[0]["mode"], "guarded");
    assert_eq!(guarded[0]["guardedToolsAvailable"], true);
    assert!(guarded.len() > read.len());
    assert!(
        guarded
            .iter()
            .skip(1)
            .all(|r| r.as_object().unwrap().len() == 3)
    );
    let mut reversed = all;
    reversed.reverse();
    assert_eq!(
        guarded,
        operator_mcp::rows(Source::PreProvisioned {
            profiles: &reversed,
            durable_operations: true
        })
        .unwrap()
    );
}
