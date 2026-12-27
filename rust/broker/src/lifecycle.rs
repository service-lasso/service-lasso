//! Fixed lifecycle operations. Secret values intentionally implement neither Debug nor Serialize.
use super::{Client, Error};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(crate) enum Operation<'a> {
    Events(&'a super::EventPage),
    Status,
    Inventory,
    Telemetry,
    Resolve,
    Writeback,
    Provision,
    #[cfg(target_os = "linux")]
    ReadAuthPolicy,
    #[cfg(target_os = "linux")]
    CreateAuthPolicy,
    #[cfg(target_os = "linux")]
    ReadOperator,
    #[cfg(target_os = "linux")]
    CreateOperator,
}
impl<'a> Operation<'a> {
    pub(crate) fn method(self) -> &'static str {
        match self {
            Self::Events(_) | Self::Status | Self::Inventory | Self::Telemetry => "GET",
            #[cfg(target_os = "linux")]
            Self::ReadAuthPolicy | Self::ReadOperator => "GET",
            _ => "POST",
        }
    }
    pub(crate) fn path(self) -> &'a str {
        match self {
            Self::Events(page) => page.endpoint(),
            Self::Status => "/v1/management/lifecycle/status",
            Self::Inventory => "/v1/management/secrets",
            Self::Telemetry => "/v1/telemetry",
            #[cfg(target_os = "linux")]
            Self::ReadAuthPolicy | Self::CreateAuthPolicy => {
                "/v1/kv/data/runtime/auth?source=local"
            }
            #[cfg(target_os = "linux")]
            Self::ReadOperator | Self::CreateOperator => {
                "/v1/kv/data/runtime/local-operator?source=local"
            }
            Self::Resolve => "/v1/resolve",
            Self::Writeback => "/v1/writeback",
            Self::Provision => "/v1/provisioning/operations/apply",
        }
    }
}
pub(crate) fn decode(data: &[u8]) -> Result<Value, Error> {
    lasso_state::decode_bounded_json(data).map_err(|_| Error::InvalidResponse)
}
fn text(value: &str, limit: usize) -> bool {
    !value.is_empty()
        && value.len() <= limit
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-/".contains(&b))
}
pub(crate) fn reference(value: &str) -> bool {
    text(value, 1024)
        && value
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}
fn lease(value: &Value) -> bool {
    value.is_object() && value.to_string().len() <= 32768
}

pub struct Secret(String);
impl Secret {
    /// Private consumer materialization only. Never forward into public logs or receipts.
    pub fn expose(&self) -> &str {
        &self.0
    }
}
pub enum Decision {
    Resolved { reference: String, value: Secret },
    Unavailable { reference: String, outcome: String },
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveRequest {
    pub request_id: String,
    pub workspace_id: String,
    pub service_id: String,
    pub identity_lease: Value,
    pub refs: Vec<String>,
}
/// Broker CLI arguments. The operator owns program selection and process custody.
pub struct LeaseRequest {
    pub service_id: String,
    pub workspace_id: String,
    pub jti: String,
    pub issued_at: String,
    pub expires_at: String,
    pub allowed_refs: Vec<String>,
    pub allowed_namespaces: Vec<String>,
    pub operations: Vec<String>,
    pub transport_binding: Option<TransportBinding>,
}
pub struct TransportBinding {
    pub kind: String,
    pub subject: String,
}
impl LeaseRequest {
    pub fn arguments(&self) -> Result<Vec<String>, Error> {
        if !text(&self.service_id, 128)
            || !text(&self.workspace_id, 128)
            || !text(&self.jti, 128)
            || self.allowed_refs.is_empty()
            || self.allowed_refs.len() > 128
            || self.allowed_namespaces.len() > 128
            || self.allowed_refs.iter().any(|s| !reference(s))
            || self.allowed_namespaces.iter().any(|s| !reference(s))
            || self.operations.is_empty()
            || self.operations.iter().any(|s| {
                !matches!(
                    s.as_str(),
                    "resolve" | "create" | "update" | "rotate" | "delete"
                )
            })
            || [&self.issued_at, &self.expires_at]
                .iter()
                .any(|s| s.len() > 64 || !s.bytes().all(|b| b.is_ascii_graphic()))
        {
            return Err(Error::InvalidConfiguration);
        }
        let mut args = vec!["admin".into(), "launch-lease".into(), "issue".into()];
        for (key, value) in [
            ("--service-id", &self.service_id),
            ("--workspace-id", &self.workspace_id),
            ("--jti", &self.jti),
            ("--issued-at", &self.issued_at),
            ("--expires-at", &self.expires_at),
        ] {
            args.extend([key.into(), value.clone()]);
        }
        for (key, values) in [
            ("--allowed-ref", &self.allowed_refs),
            ("--allowed-namespace", &self.allowed_namespaces),
            ("--operation", &self.operations),
        ] {
            for value in values {
                args.extend([key.into(), value.clone()]);
            }
        }
        if let Some(binding) = &self.transport_binding {
            let valid = match binding.kind.as_str() {
                "unix-uid" => {
                    !binding.subject.is_empty()
                        && binding.subject.len() <= 20
                        && binding.subject.bytes().all(|b| b.is_ascii_digit())
                }
                "windows-sid" => {
                    binding.subject.starts_with("S-1-")
                        && binding.subject.len() <= 184
                        && binding
                            .subject
                            .bytes()
                            .all(|b| b.is_ascii_digit() || b == b'-' || b == b'S')
                }
                _ => false,
            };
            if !valid {
                return Err(Error::InvalidConfiguration);
            }
            args.extend([
                "--transport-binding-kind".into(),
                binding.kind.clone(),
                "--transport-binding-subject".into(),
                binding.subject.clone(),
            ]);
        }
        Ok(args)
    }
    pub fn parse_output(data: &[u8]) -> Result<Value, Error> {
        if data.len() > 65536 {
            return Err(Error::TooLarge);
        }
        let value = decode(data)?;
        if value["outcome"] != "ready" || !lease(&value["lease"]) {
            return Err(Error::InvalidResponse);
        }
        Ok(value["lease"].clone())
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WritebackRequest {
    pub request_id: String,
    pub identity: Identity,
    pub identity_lease: Value,
    pub policy: WritePolicy,
    pub operation: String,
    pub namespace: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub value: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub service_id: String,
    pub expires_at: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WritePolicy {
    pub allowed_namespaces: Vec<String>,
    pub allowed_operations: Vec<String>,
}
pub struct ProvisionRequest {
    pub request_id: String,
    pub workspace_id: String,
    pub identity: Identity,
    pub identity_lease: Value,
    pub policy: WritePolicy,
    pub namespace: String,
    pub reference: String,
    pub operation: String,
    pub reason: String,
}
impl Client {
    async fn operation(
        &self,
        operation: Operation<'_>,
        body: &impl Serialize,
    ) -> Result<Value, Error> {
        let payload = serde_json::to_vec(body).map_err(|_| Error::InvalidConfiguration)?;
        if payload.len() > 1_048_576 {
            return Err(Error::TooLarge);
        }
        tokio::time::timeout(self.deadline, self.connect(operation, payload))
            .await
            .map_err(|_| Error::Timeout)?
    }
    pub async fn resolve(&self, request: &ResolveRequest) -> Result<Vec<Decision>, Error> {
        if !text(&request.request_id, 128)
            || !text(&request.workspace_id, 128)
            || !text(&request.service_id, 128)
            || !lease(&request.identity_lease)
            || request.refs.is_empty()
            || request.refs.len() > 128
            || request.refs.iter().any(|s| !reference(s))
        {
            return Err(Error::InvalidConfiguration);
        }
        let expected: BTreeSet<_> = request.refs.iter().cloned().collect();
        if expected.len() != request.refs.len() {
            return Err(Error::InvalidConfiguration);
        }
        let mut body = serde_json::to_value(request).map_err(|_| Error::InvalidConfiguration)?;
        body["purpose"] = "service_startup".into();
        let value = self.operation(Operation::Resolve, &body).await?;
        if value["requestId"] != request.request_id {
            return Err(Error::InvalidResponse);
        }
        let rows = value["results"].as_array().ok_or(Error::InvalidResponse)?;
        let mut seen = BTreeSet::new();
        let mut decisions = Vec::new();
        for row in rows {
            let reference = row["ref"].as_str().ok_or(Error::InvalidResponse)?;
            if !expected.contains(reference) || !seen.insert(reference.to_owned()) {
                return Err(Error::InvalidResponse);
            }
            let outcome = row["outcome"].as_str().ok_or(Error::InvalidResponse)?;
            let decision = if outcome == "ready" {
                let secret = row["value"]
                    .as_str()
                    .filter(|s| s.len() <= 32768 && !s.contains('\0'))
                    .ok_or(Error::InvalidResponse)?;
                Decision::Resolved {
                    reference: reference.into(),
                    value: Secret(secret.into()),
                }
            } else {
                if !matches!(
                    outcome,
                    "missing_ref"
                        | "missing"
                        | "locked"
                        | "source_auth_required"
                        | "auth_required"
                        | "policy_denied"
                        | "source_unavailable"
                        | "unavailable"
                ) {
                    return Err(Error::InvalidResponse);
                }
                Decision::Unavailable {
                    reference: reference.into(),
                    outcome: outcome.into(),
                }
            };
            decisions.push(decision);
        }
        if seen != expected {
            return Err(Error::InvalidResponse);
        }
        Ok(decisions)
    }
    pub async fn provision(&self, request: &ProvisionRequest) -> Result<(), Error> {
        if !text(&request.request_id, 128)
            || !text(&request.workspace_id, 128)
            || !text(&request.identity.service_id, 128)
            || !lease(&request.identity_lease)
            || !reference(&request.namespace)
            || !reference(&request.reference)
            || !matches!(request.operation.as_str(), "create" | "rotate")
            || !request
                .policy
                .allowed_namespaces
                .contains(&request.namespace)
            || !request
                .policy
                .allowed_operations
                .contains(&request.operation)
            || request.reason.trim().is_empty()
            || request.reason.len() > 1024
        {
            return Err(Error::InvalidConfiguration);
        }
        let full_ref = format!("{}/{}", request.namespace, request.reference);
        let body = serde_json::json!({"requestId":request.request_id,"workspaceId":request.workspace_id,"serviceId":request.identity.service_id,"ref":full_ref,
            "operation":request.operation,"generationMode":"broker_generated","reason":request.reason,"confirm":true,
            "identity":request.identity,"identityLease":request.identity_lease,"policy":request.policy,
            "generatedValuePolicy":{"kind":"opaque","lengthClass":"32_bytes","entropyClass":"cryptographic","rotationPolicy":"first_run_then_operator_rotation"}});
        let value = self.operation(Operation::Provision, &body).await?;
        if value["requestId"] != request.request_id
            || value["serviceId"] != "@secretsbroker"
            || value["ownerServiceId"] != request.identity.service_id
            || value["ref"] != full_ref
            || value["operation"] != request.operation
            || value["outcome"] != "applied"
            || value["applied"] != true
        {
            return Err(Error::InvalidResponse);
        }
        Ok(())
    }
    pub async fn writeback(&self, request: &WritebackRequest) -> Result<(), Error> {
        if !text(&request.request_id, 128)
            || !text(&request.identity.service_id, 128)
            || !lease(&request.identity_lease)
            || !reference(&request.namespace)
            || !reference(&request.reference)
            || request.value.len() > 32768
            || request.value.contains('\0')
            || !request
                .policy
                .allowed_namespaces
                .contains(&request.namespace)
            || !request
                .policy
                .allowed_operations
                .contains(&request.operation)
            || !matches!(
                request.operation.as_str(),
                "create" | "update" | "rotate" | "delete"
            )
        {
            return Err(Error::InvalidConfiguration);
        }
        let mut body = serde_json::to_value(request).map_err(|_| Error::InvalidConfiguration)?;
        body["metadata"] =
            serde_json::json!({"sourceId":format!("generated:{}",request.identity.service_id)});
        let value = self.operation(Operation::Writeback, &body).await?;
        if value["requestId"] != request.request_id
            || value["serviceId"] != "@secretsbroker"
            || value["ownerServiceId"] != request.identity.service_id
            || value["outcome"] != "ready"
            || value["ref"] != format!("{}/{}", request.namespace, request.reference)
        {
            return Err(Error::InvalidResponse);
        }
        Ok(())
    }
}
