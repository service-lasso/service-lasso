//! Public names from actual admitted MCP profiles, never requested capabilities.
use lasso_api::{Query, Role};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub enum Source<'a> {
    PreProvisioned {
        profiles: &'a [Role],
        durable_operations: bool,
    },
    Unavailable,
}
const PROFILES: [Role; 7] = [
    Role::McpReader,
    Role::AuditReader,
    Role::LogReader,
    Role::Lifecycle,
    Role::Configuration,
    Role::RuntimeAdmin,
    Role::Updates,
];
fn guarded(role: Role) -> bool {
    matches!(
        role,
        Role::Lifecycle | Role::Configuration | Role::RuntimeAdmin | Role::Updates
    )
}
fn name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.as_bytes()[0].is_ascii_alphabetic()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" _.-".contains(&b))
}
fn descriptors(role: Role, method: &str, key: &str) -> Option<Vec<String>> {
    let decision = Query {
        epoch: 1,
        revision: 0,
        request_id: "operator-mcp-metadata".into(),
        role,
        method: "POST".into(),
        target: "/api/mcp".into(),
        body: json!({"jsonrpc":"2.0","id":1,"method":method,"params":{}}),
        services: vec![],
        audit: vec![],
        digest: String::new(),
        binding: "metadata-only".into(),
    }
    .decide()
    .ok()?;
    if decision.status != 200 || decision.effect.is_some() || decision.result.get("error").is_some()
    {
        return None;
    }
    let values = decision.result["result"][key].as_array()?;
    if values.len() > 4096 {
        return None;
    }
    values
        .iter()
        .map(|v| {
            let value = v["name"].as_str()?;
            name(value).then(|| value.to_string())
        })
        .collect()
}
pub fn rows(source: Source<'_>) -> Option<Vec<Value>> {
    let Source::PreProvisioned {
        profiles,
        durable_operations,
    } = source
    else {
        return None;
    };
    if profiles.len() > PROFILES.len()
        || profiles
            .iter()
            .enumerate()
            .any(|(i, r)| !PROFILES.contains(r) || profiles[..i].contains(r))
    {
        return None;
    }
    let is_guarded = profiles.iter().any(|r| guarded(*r));
    if is_guarded && !durable_operations {
        return None;
    }
    let mode = if profiles.is_empty() {
        "disabled"
    } else if is_guarded {
        "guarded"
    } else {
        "read-only"
    };
    let mut rows = vec![
        json!({"kind":"status","rowId":"mcp-status","mode":mode,"enabled":!profiles.is_empty(),"guardedToolsAvailable":is_guarded,"durableOperationsAvailable":!profiles.is_empty()&&durable_operations}),
    ];
    let mut guarded_tools = 0;
    for (method, key, kind) in [
        ("tools/list", "tools", "tool"),
        ("resources/list", "resources", "resource"),
        (
            "resources/templates/list",
            "resourceTemplates",
            "resource_template",
        ),
    ] {
        let mut seen = BTreeSet::new();
        for role in PROFILES.into_iter().filter(|r| profiles.contains(r)) {
            let names = descriptors(role, method, key)?;
            if kind == "tool" && guarded(role) {
                guarded_tools += names.len();
            }
            for value in names {
                if !seen.insert(value.clone()) {
                    continue;
                }
                let index = rows.len() - 1;
                rows.push(json!({"kind":kind,"name":value,"rowId":format!("mcp-{kind}-{index}")}));
            }
        }
    }
    if (is_guarded && guarded_tools == 0)
        || rows.len() > 4096
        || rows
            .iter()
            .any(|r| serde_json::to_vec(r).map_or(true, |b| b.len() > 8192))
        || serde_json::to_vec(&rows).ok()?.len() > 4194304
    {
        return None;
    }
    Some(rows)
}
