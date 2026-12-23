//! Disposable reference-peer controller. Emits decisions only, never values or leases.
use lasso_broker::{
    Auth, Client, Decision, Identity, Options, ProvisionRequest, ResolveRequest, WritePolicy,
    WritebackRequest, resolve,
};
use lasso_broker::{IssuedLease, LeaseIssuer, policy::Policy};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::{
    io::{self, Read},
    time::Duration,
};
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    target: String,
    token: String,
    lease: Value,
    service: String,
    workspace: String,
    namespace: String,
    reference: String,
    expected: String,
    request_id: String,
    action: String,
    #[serde(default)]
    leases: Vec<Value>,
    manifest: Option<Value>,
}
struct Issuer {
    leases: VecDeque<Value>,
    sequence: u64,
}
impl LeaseIssuer for Issuer {
    fn issue(&mut self, _: &Policy) -> Result<IssuedLease, lasso_broker::Error> {
        self.sequence += 1;
        Ok(IssuedLease {
            lease: self
                .leases
                .pop_front()
                .ok_or(lasso_broker::Error::InvalidConfiguration)?,
            request_id: format!("materialize-{}", self.sequence),
            expires_at: "2099-01-01T00:00:00Z".into(),
        })
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("{error}");
        std::process::exit(1)
    }
}
async fn run() -> Result<(), String> {
    let mut bytes = Vec::new();
    io::stdin()
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| "input")?;
    if bytes.len() > 65536 {
        return Err("input bound".into());
    }
    let i: Input = serde_json::from_slice(&bytes).map_err(|_| "input")?;
    let target = if let Some(socket) = i.target.strip_prefix("unix:") {
        resolve(Options {
            socket: Some(socket),
            ..Default::default()
        })
    } else if let Some(pipe) = i.target.strip_prefix("pipe:") {
        resolve(Options {
            pipe: Some(pipe),
            ..Default::default()
        })
    } else {
        return Err("target".into());
    }
    .map_err(|e| format!("{e:?}"))?;
    let client = Client::new(target, Auth::TokenHeader, &i.token, Duration::from_secs(3))
        .map_err(|e| format!("{e:?}"))?;
    let result = if i.action == "materialize" {
        let policy = Policy::parse(&i.manifest.ok_or("manifest")?, &i.workspace)
            .map_err(|e| format!("{e:?}"))?
            .ok_or("policy")?;
        let mut issuer = Issuer {
            leases: i.leases.into(),
            sequence: 0,
        };
        let values = client
            .materialize(&policy, &mut issuer)
            .await
            .map_err(|e| format!("{e:?}"))?;
        let aliases = values.aliases(&policy);
        let token = aliases.get("TOKEN").ok_or("required import")?;
        json!({"materialized":true,"length":token.len(),"digest":format!("{:x}",Sha256::digest(token.as_bytes())),"optionalAbsent":!aliases.contains_key("OPTIONAL"),"leasesUsed":issuer.sequence})
    } else if i.action == "resolve" {
        let rows = client
            .resolve(&ResolveRequest {
                request_id: i.request_id,
                workspace_id: i.workspace,
                service_id: i.service,
                identity_lease: i.lease,
                refs: vec![format!("{}/{}", i.namespace, i.reference)],
            })
            .await
            .map_err(|e| format!("{e:?}"))?;
        match &rows[0] {
            Decision::Resolved { value, .. } => {
                json!({"resolved":true,"matches":value.expose()==i.expected})
            }
            Decision::Unavailable { outcome, .. } => json!({"resolved":false,"outcome":outcome}),
        }
    } else if i.action == "generate" {
        client
            .provision(&ProvisionRequest {
                request_id: i.request_id,
                workspace_id: i.workspace,
                identity: Identity {
                    service_id: i.service,
                    expires_at: "2099-01-01T00:00:00Z".into(),
                },
                identity_lease: i.lease,
                policy: WritePolicy {
                    allowed_namespaces: vec![i.namespace.clone()],
                    allowed_operations: vec!["create".into()],
                },
                namespace: i.namespace,
                reference: i.reference,
                operation: "create".into(),
                reason: "disposable reference protocol proof".into(),
            })
            .await
            .map_err(|e| format!("{e:?}"))?;
        json!({"generated":true})
    } else {
        client
            .writeback(&WritebackRequest {
                request_id: i.request_id,
                identity: Identity {
                    service_id: i.service,
                    expires_at: "2099-01-01T00:00:00Z".into(),
                },
                identity_lease: i.lease,
                policy: WritePolicy {
                    allowed_namespaces: vec![i.namespace.clone()],
                    allowed_operations: vec![i.action.clone()],
                },
                operation: i.action,
                namespace: i.namespace,
                reference: i.reference,
                value: i.expected,
            })
            .await
            .map_err(|e| format!("{e:?}"))?;
        json!({"written":true})
    };
    println!("{result}");
    Ok(())
}
