//! Conservative inspection of existing reference envelopes, never PID adoption.
use crate::{Error, MAX_BYTES, MAX_NATIVE_BYTES, Workspace, io, json};
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy)]
pub struct Policy {
    pub relative_path: &'static str,
    pub schema_name: &'static str,
    pub unversioned_legacy: bool,
}

pub const WORKSPACE_POLICIES: [Policy; 5] = [
    Policy {
        relative_path: ".service-lasso/processes.json",
        schema_name: "process-ownership",
        unversioned_legacy: false,
    },
    Policy {
        relative_path: ".service-lasso/runtime-generations.json",
        schema_name: "runtime-generation",
        unversioned_legacy: false,
    },
    Policy {
        relative_path: ".service-lasso/runtime-instance.json",
        schema_name: "runtime-instance",
        unversioned_legacy: true,
    },
    Policy {
        relative_path: ".service-lasso/startup-transaction.json",
        schema_name: "startup-transaction",
        unversioned_legacy: false,
    },
    Policy {
        relative_path: "runtime/endpoint-allocation.json",
        schema_name: "endpoint-allocation",
        unversioned_legacy: false,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Classification {
    Missing,
    Current,
    Legacy,
    Corrupt,
    UnsupportedOld,
    UnsupportedNew,
    Redirected,
    Oversized,
    Untrusted,
}
#[derive(Debug)]
pub struct Inspection {
    pub classification: Classification,
    /// Raw validated JSON; callers must reconcile runtime identities separately.
    pub value: Option<Value>,
}

pub(crate) fn inspect(workspace: &Workspace, policy: &Policy) -> Inspection {
    match inspect_inner(workspace, policy) {
        Ok(result) => result,
        Err(error) => Inspection {
            value: None,
            classification: match error {
                Error::Io(e) if e.kind() == std::io::ErrorKind::NotFound => Classification::Missing,
                Error::UnsafePath => Classification::Redirected,
                Error::Oversized => Classification::Oversized,
                Error::Owner => Classification::Untrusted,
                _ => Classification::Corrupt,
            },
        },
    }
}
fn inspect_inner(workspace: &Workspace, policy: &Policy) -> crate::Result<Inspection> {
    workspace.verify()?;
    // Only the closed existing reference inventory is admitted. Caller-provided
    // path strings cannot turn this API into an arbitrary filesystem reader.
    if !WORKSPACE_POLICIES.iter().any(|known| {
        known.relative_path == policy.relative_path
            && known.schema_name == policy.schema_name
            && known.unversioned_legacy == policy.unversioned_legacy
    }) {
        return Err(Error::UnsafePath);
    }
    let parts: Vec<_> = policy.relative_path.split('/').collect();
    let mut dir = workspace.root.try_clone()?;
    for part in &parts[..parts.len() - 1] {
        dir = io::child(&dir, part, false)?;
    }
    let Some(bytes) = io::read(&dir, parts[parts.len() - 1])? else {
        return Ok(Inspection {
            classification: Classification::Missing,
            value: None,
        });
    };
    let value = json::parse(&bytes, MAX_BYTES, 4096)?;
    let record = value.as_object().ok_or(Error::Corrupt)?;
    let version = record.get("version").and_then(Value::as_u64);
    let schema = record.get("schemaVersion").and_then(Value::as_str);
    let expected = format!("service-lasso.{}.v2", policy.schema_name);
    let classification = if version == Some(2) && schema == Some(expected.as_str()) {
        json::parse(&bytes, MAX_NATIVE_BYTES, 256)?;
        let root = workspace.path.to_str().ok_or(Error::UnsafePath)?;
        let workspace_id = format!("slw_{:x}", Sha256::digest(root.as_bytes()));
        if record.get("workspaceId").and_then(Value::as_str) != Some(&workspace_id[..20])
            || !same_path(record.get("canonicalWorkspaceRoot"), root)
        {
            return Err(Error::Corrupt);
        }
        Classification::Current
    } else if version == Some(1)
        || policy.unversioned_legacy && version.is_none() && schema.is_none()
    {
        if let Some(schema) = schema {
            if schema != format!("service-lasso.{}.v1", policy.schema_name) {
                return Err(Error::Corrupt);
            }
        }
        if policy.schema_name != "runtime-generation" {
            json::parse(&bytes, MAX_NATIVE_BYTES, 256)?;
        }
        Classification::Legacy
    } else {
        return Ok(Inspection {
            classification: if version.is_some_and(|v| v > 2)
                || schema.is_some_and(|s| {
                    s.starts_with(&format!("service-lasso.{}.v", policy.schema_name))
                        && s != expected
                        && !s.ends_with(".v1")
                }) {
                Classification::UnsupportedNew
            } else if version == Some(0) {
                Classification::UnsupportedOld
            } else {
                Classification::Corrupt
            },
            value: None,
        });
    };
    let root = workspace.path.to_str().ok_or(Error::UnsafePath)?;
    let valid = match policy.schema_name {
        "process-ownership" => record.get("entries").is_some_and(Value::is_array),
        "runtime-generation" => record.get("generations").is_some_and(Value::is_array),
        "runtime-instance" => {
            let instance = if classification == Classification::Current {
                &value["instance"]
            } else {
                &value
            };
            strings(
                instance,
                &[
                    "instanceId",
                    "servicesRoot",
                    "workspaceRoot",
                    "apiUrl",
                    "startedAt",
                    "updatedAt",
                ],
            ) && instance["pid"].as_i64().is_some_and(|v| v > 0)
                && instance["apiPort"]
                    .as_u64()
                    .is_some_and(|v| v > 0 && v <= 65535)
                && same_path(instance.get("workspaceRoot"), root)
        }
        "startup-transaction" => {
            strings(
                &value,
                &[
                    "transactionId",
                    "generationId",
                    "instanceId",
                    "servicesRoot",
                    "workspaceRoot",
                    "startedAt",
                    "updatedAt",
                ],
            ) && same_path(value.get("workspaceRoot"), root)
                && ["active", "committed", "rolled_back", "blocked"]
                    .contains(&value["status"].as_str().unwrap_or(""))
                && [
                    "preflight_reconciliation",
                    "allocation_reserved",
                    "configuration_materialized",
                    "process_spawned",
                    "ownership_persisted",
                    "owned_readiness_proven",
                    "generation_committed",
                ]
                .contains(&value["phase"].as_str().unwrap_or(""))
        }
        "endpoint-allocation" => {
            strings(
                &value,
                &["allocationId", "laneId", "servicesRoot", "workspaceRoot"],
            ) && same_path(value.get("workspaceRoot"), root)
                && ["reserved", "released"].contains(&value["phase"].as_str().unwrap_or(""))
                && value["endpoints"].is_array()
        }
        _ => false,
    };
    if !valid {
        return Err(Error::Corrupt);
    }
    Ok(Inspection {
        classification,
        value: Some(value),
    })
}
fn strings(value: &Value, keys: &[&str]) -> bool {
    keys.iter()
        .all(|key| value[key].as_str().is_some_and(|s| !s.is_empty()))
}
fn same_path(value: Option<&Value>, root: &str) -> bool {
    let Some(path) = value.and_then(Value::as_str) else {
        return false;
    };
    #[cfg(windows)]
    {
        path.eq_ignore_ascii_case(root)
    }
    #[cfg(not(windows))]
    {
        path == root
    }
}
