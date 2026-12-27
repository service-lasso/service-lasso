//! The process capability is deliberately separate from every HTTP credential.
//! All protocol work runs through the ordinary supervisor and policy worker.
use super::{Call, Role};
use anyhow::{Result, ensure};
use lasso_api::wire;
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{env, io, sync::mpsc};
use tokio::sync::oneshot;

pub(super) struct Profile {
    roles: Vec<Role>,
    actor: [u8; 32],
    pub(super) credential_digest: [u8; 32],
}

fn identity(s: &str) -> bool {
    (1..=200).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:@/-".contains(&b))
}

pub(super) fn enabled() -> bool {
    env::var_os("SERVICE_LASSO_MCP_STDIO").as_deref() == Some("1".as_ref())
}

pub(super) fn configured() -> Result<Option<Profile>> {
    if !enabled() {
        return Ok(None);
    }
    let required = |key| env::var(key).map_err(|_| anyhow::anyhow!("invalid stdio identity"));
    let credential = required("SERVICE_LASSO_MCP_STDIO_CREDENTIAL")?;
    let actor = required("SERVICE_LASSO_MCP_STDIO_ACTOR")?;
    let client = required("SERVICE_LASSO_MCP_STDIO_CLIENT_ID")?;
    ensure!(
        !credential.trim().is_empty()
            && credential.len() <= 16384
            && identity(&actor)
            && identity(&client),
        "invalid stdio identity"
    );
    let scopes = match env::var("SERVICE_LASSO_MCP_STDIO_SCOPES") {
        Ok(s) => s,
        Err(env::VarError::NotPresent) => String::new(),
        Err(_) => anyhow::bail!("invalid stdio scopes"),
    };
    let scopes = if scopes.trim().is_empty() {
        "service-lasso:read service-lasso:logs:read"
    } else {
        &scopes
    };
    let guarded = match env::var("SERVICE_LASSO_MCP_MODE") {
        Err(env::VarError::NotPresent) => false,
        Ok(s) if super::http_mcp::normalized(&s).eq_ignore_ascii_case("guarded") => true,
        Ok(s)
            if super::http_mcp::normalized(&s).is_empty()
                || super::http_mcp::normalized(&s).eq_ignore_ascii_case("read-only") =>
        {
            false
        }
        _ => anyhow::bail!("stdio transport unavailable"),
    };
    let mut roles = vec![];
    for scope in scopes
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
    {
        let role = match scope {
            "service-lasso:read" => Role::McpReader,
            "service-lasso:logs:read" => Role::LogReader,
            "service-lasso:audit:read" => Role::AuditReader,
            "service-lasso:lifecycle:write" => Role::Lifecycle,
            "service-lasso:config:write" => Role::Configuration,
            "service-lasso:update:write" => Role::Updates,
            "service-lasso:runtime:admin" => Role::RuntimeAdmin,
            _ => anyhow::bail!("invalid stdio scopes"),
        };
        if !guarded && !matches!(role, Role::McpReader | Role::LogReader | Role::AuditReader) {
            continue;
        }
        if !roles.contains(&role) {
            roles.push(role);
        }
    }
    ensure!(
        roles.contains(&Role::McpReader),
        "stdio read scope required"
    );
    // Sort for stable operation ownership across equivalent scope lists.
    roles.sort_by_key(|role| *role as u8);
    let actor = Sha256::digest(serde_json::to_vec(&(
        "stdio-v1",
        actor,
        client,
        &roles,
        credential.trim(),
    ))?)
    .into();
    Ok(Some(Profile {
        roles,
        actor,
        credential_digest: super::hash(credential.trim().as_bytes()),
    }))
}

fn failure(id: &V, code: i32, message: &str) -> V {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

impl Profile {
    fn request(&self, tx: &mpsc::SyncSender<super::Work>, role: Role, body: &V) -> Result<V> {
        let (reply, rx) = oneshot::channel();
        tx.try_send(super::Work::Request(Box::new(Call {
            terminal: None,
            browser: false,
            catalog: None,
            inventory: None,
            manifest: None,
            method: "POST".into(),
            target: "/api/mcp".into(),
            key: None,
            body: body.clone(),
            role,
            actor: self.actor,
            stdio: true,
            reply,
        })))
        .map_err(|_| anyhow::anyhow!("owner busy"))?;
        let (status, result) = rx.blocking_recv()?;
        ensure!(
            status == 200 && result["jsonrpc"] == "2.0" && result["id"] == body["id"],
            "owner unavailable"
        );
        Ok(result)
    }

    fn dispatch(&self, tx: &mpsc::SyncSender<super::Work>, body: &V) -> Result<V> {
        let method = body["method"].as_str().unwrap_or_default();
        if method == "tools/list" {
            let mut result = self.request(tx, Role::McpReader, body)?;
            let tools = result["result"]["tools"]
                .as_array_mut()
                .ok_or_else(|| anyhow::anyhow!("missing tools"))?;
            for &role in &self.roles {
                if role == Role::McpReader {
                    continue;
                }
                let extra = self.request(tx, role, body)?;
                for tool in extra["result"]["tools"]
                    .as_array()
                    .ok_or_else(|| anyhow::anyhow!("missing tools"))?
                {
                    if !tools.iter().any(|item| item["name"] == tool["name"]) {
                        tools.push(tool.clone());
                    }
                }
            }
            return Ok(result);
        }
        let mut role = Role::McpReader;
        if method == "tools/call" {
            let tool = body["params"]["name"].as_str().unwrap_or_default();
            // Updates owns cancellable operations. Other operation queries use
            // the same process binding regardless of the dispatch role.
            for &candidate in &self.roles {
                if (candidate == Role::AuditReader && tool == "service_lasso_audit_search")
                    || (candidate == Role::LogReader && tool == lasso_api::mcp_logs::TOOL)
                    || lasso_api::guarded_tool(candidate, tool)
                {
                    role = candidate;
                    if role == Role::Updates {
                        break;
                    }
                }
            }
        }
        self.request(tx, role, body)
    }

    pub(super) fn serve(self, tx: mpsc::SyncSender<super::Work>) -> Result<()> {
        let mut input = io::stdin().lock();
        let mut out = io::stdout().lock();
        while let Ok(raw) = wire::read_frame(&mut input, 1_048_577) {
            let Ok(body) = lasso_state::decode_bounded_json(&raw) else {
                wire::write_frame(&mut out, &failure(&V::Null, -32700, "Parse error"))?;
                continue;
            };
            let id = &body["id"];
            let valid = body["jsonrpc"] == "2.0" && body["method"].is_string();
            if valid && body.get("id").is_none() {
                // Never execute effects in a notification.
                continue;
            }
            let result = if valid && (id.is_string() || id.is_i64()) {
                self.dispatch(&tx, &body)
                    .unwrap_or_else(|_| failure(id, -32603, "Owner unavailable"))
            } else {
                failure(&V::Null, -32600, "Invalid Request")
            };
            wire::write_frame(&mut out, &result)?;
        }
        Ok(())
    }
}
