//! In-memory launch resolution. No values are written to files, receipts or diagnostics.
use crate::{
    Client, Decision, Error, Identity, ProvisionRequest, ResolveRequest, Secret, WritePolicy,
    policy::Policy,
};
use serde_json::Value;
use std::collections::BTreeMap;

pub struct IssuedLease {
    pub lease: Value,
    pub request_id: String,
    pub expires_at: String,
}
/// The native owner executes only the declared, verified Broker CLI under custody.
pub trait LeaseIssuer {
    fn issue(&mut self, policy: &Policy) -> Result<IssuedLease, Error>;
}
pub struct LaunchValues {
    values: BTreeMap<String, Secret>,
}
impl LaunchValues {
    pub fn value(&self, reference: &str) -> Option<&Secret> {
        self.values.get(reference)
    }
    /// Only for constructing a private process environment.
    pub fn aliases(&self, policy: &Policy) -> BTreeMap<String, String> {
        policy
            .imports
            .iter()
            .filter_map(|i| {
                Some((
                    i.alias.clone()?,
                    self.value(&i.reference)?.expose().to_owned(),
                ))
            })
            .collect()
    }
}
impl Client {
    async fn lookup(
        &self,
        policy: &Policy,
        issuer: &mut impl LeaseIssuer,
    ) -> Result<Vec<Decision>, Error> {
        if policy.references().is_empty() {
            return Ok(Vec::new());
        }
        let issued = issuer.issue(policy)?;
        self.resolve(&ResolveRequest {
            request_id: issued.request_id,
            workspace_id: policy.workspace.clone(),
            service_id: policy.service_id.clone(),
            identity_lease: issued.lease,
            refs: policy.references().to_vec(),
        })
        .await
    }
    /// Read-only required-input validation before native dependency effects.
    pub async fn preflight_inputs(
        &self,
        policy: &Policy,
        issuer: &mut impl LeaseIssuer,
    ) -> Result<(), Error> {
        let decisions = self.lookup(policy, issuer).await?;
        validate_required(policy, &decisions)
    }
    async fn resolve_values(
        &self,
        policy: &Policy,
        issuer: &mut impl LeaseIssuer,
        startup: bool,
    ) -> Result<BTreeMap<String, Secret>, Error> {
        let mut decisions = self.lookup(policy, issuer).await?;
        if startup {
            validate_required(policy, &decisions)?;
        }
        let mut generated = false;
        if let Some(writeback) = &policy.writeback {
            for capture in &writeback.generated_secrets {
                let export = policy
                    .exports
                    .iter()
                    .find(|e| e.reference == capture.reference)
                    .ok_or(Error::InvalidConfiguration)?;
                let full_ref = format!("{}/{}", export.namespace, capture.reference);
                match decisions.iter().find(|d| match d {
                    Decision::Resolved { reference, .. }
                    | Decision::Unavailable { reference, .. } => reference == &full_ref,
                }) {
                    Some(Decision::Resolved { .. }) => continue,
                    Some(Decision::Unavailable { outcome, .. })
                        if matches!(outcome.as_str(), "missing" | "missing_ref") => {}
                    _ if startup && !capture.required && !export.required => continue,
                    _ => return Err(Error::Denied),
                }
                let issued = issuer.issue(policy)?;
                self.provision(&ProvisionRequest {
                    request_id: issued.request_id,
                    workspace_id: policy.workspace.clone(),
                    identity: Identity {
                        service_id: policy.service_id.clone(),
                        expires_at: issued.expires_at,
                    },
                    identity_lease: issued.lease,
                    policy: WritePolicy {
                        allowed_namespaces: writeback.allowed_namespaces.clone(),
                        allowed_operations: writeback.allowed_operations.clone(),
                    },
                    namespace: export.namespace.clone(),
                    reference: capture.reference.clone(),
                    operation: "create".into(),
                    reason: writeback
                        .audit_reason
                        .clone()
                        .unwrap_or_else(|| "declared first-run producer provisioning".into()),
                })
                .await?;
                generated = true;
            }
        }
        if generated {
            decisions = self.lookup(policy, issuer).await?;
        }
        let mut full_values = BTreeMap::new();
        for decision in decisions {
            if let Decision::Resolved { reference, value } = decision {
                full_values.insert(reference, value);
            }
        }
        Ok(full_values)
    }

    /// Bootstrap confirms each generated export even when it is never imported.
    pub async fn provision_declared(
        &self,
        policy: &Policy,
        issuer: &mut impl LeaseIssuer,
    ) -> Result<usize, Error> {
        let write = policy.writeback().ok_or(Error::InvalidConfiguration)?;
        let values = self.resolve_values(policy, issuer, false).await?;
        for item in &write.generated_secrets {
            let export = policy
                .exports()
                .iter()
                .find(|e| e.reference == item.reference)
                .ok_or(Error::InvalidConfiguration)?;
            if !values.contains_key(&format!("{}/{}", export.namespace, item.reference)) {
                return Err(Error::Denied);
            }
        }
        Ok(write.generated_secrets.len())
    }

    pub async fn materialize(
        &self,
        policy: &Policy,
        issuer: &mut impl LeaseIssuer,
    ) -> Result<LaunchValues, Error> {
        let mut full_values = self.resolve_values(policy, issuer, true).await?;
        for export in policy.exports.iter().filter(|e| e.required) {
            if !full_values.contains_key(&format!("{}/{}", export.namespace, export.reference)) {
                return Err(Error::Denied);
            }
        }
        let mut values = BTreeMap::new();
        for import in &policy.imports {
            match full_values.remove(&format!("{}/{}", import.namespace, import.reference)) {
                Some(value) => {
                    values.insert(import.reference.clone(), value);
                }
                None if import.required => return Err(Error::Denied),
                None => (),
            }
        }
        // Generated exports without an import are deliberately not handed to a
        // process. They remain Broker-owned and may be resolved only by grants.
        Ok(LaunchValues { values })
    }
}

fn validate_required(policy: &Policy, decisions: &[Decision]) -> Result<(), Error> {
    // A missing required input may be satisfied only by a declared producer.
    // Reject all other required failures before any producer mutation.
    for import in policy.imports.iter().filter(|i| i.required) {
        let full_ref = format!("{}/{}", import.namespace, import.reference);
        match decisions.iter().find(|d| match d {
            Decision::Resolved { reference, .. } | Decision::Unavailable { reference, .. } => {
                reference == &full_ref
            }
        }) {
            Some(Decision::Resolved { .. }) => (),
            Some(Decision::Unavailable { outcome, .. })
                if matches!(outcome.as_str(), "missing" | "missing_ref")
                    && policy.writeback.as_ref().is_some_and(|w| {
                        w.generated_secrets.iter().any(|g| {
                            g.reference == import.reference
                                && policy.exports.iter().any(|e| {
                                    e.reference == g.reference && e.namespace == import.namespace
                                })
                        })
                    }) => {}
            _ => return Err(Error::Denied),
        }
    }
    Ok(())
}
