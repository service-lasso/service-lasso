//! Current-manifest Broker scopes. No credentials or launch values enter this plan.
use crate::{Error, LeaseRequest};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Import {
    pub namespace: String,
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(rename = "as")]
    pub alias: Option<String>,
    #[serde(default)]
    pub required: bool,
    pub on_change: Option<Reaction>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reaction {
    pub mode: String,
    pub reason: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Export {
    pub namespace: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub source: String,
    #[serde(default)]
    pub required: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Generated {
    #[serde(rename = "ref")]
    pub reference: String,
    pub source: String,
    pub operation: Option<String>,
    #[serde(default)]
    pub required: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Writeback {
    #[serde(default)]
    pub allowed_namespaces: Vec<String>,
    #[serde(default)]
    pub allowed_operations: Vec<String>,
    #[serde(default)]
    pub allowed_refs: Vec<String>,
    #[serde(default)]
    pub allow_overwrite: bool,
    pub audit_reason: Option<String>,
    #[serde(default)]
    pub generated_secrets: Vec<Generated>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Access {
    service_id: Option<String>,
    workspace: Option<String>,
    #[serde(default)]
    grants: Vec<Grant>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Grant {
    namespace: String,
    scope: Option<String>,
    refs: Option<Vec<String>>,
    operations: Vec<String>,
    purpose: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Bucket {
    namespace: String,
    kind: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Declaration {
    enabled: Option<bool>,
    namespace: Option<String>,
    #[serde(default)]
    buckets: Vec<Bucket>,
    #[serde(default)]
    imports: Vec<Import>,
    #[serde(default)]
    exports: Vec<Export>,
    access_policy: Option<Access>,
    writeback: Option<Writeback>,
}
pub struct Policy {
    pub(crate) service_id: String,
    pub(crate) workspace: String,
    pub(crate) imports: Vec<Import>,
    pub(crate) exports: Vec<Export>,
    pub(crate) writeback: Option<Writeback>,
    refs: Vec<String>,
    namespaces: Vec<String>,
    operations: Vec<String>,
}
fn reference(s: &str) -> bool {
    s.len() <= 1024
        && !s.is_empty()
        && s.split('/').all(|p| {
            !p.is_empty()
                && p != "."
                && p != ".."
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
        })
}
fn id(s: &str) -> bool {
    reference(s) && !s.contains('/') && s.len() <= 128
}
fn operation(s: &str) -> bool {
    matches!(s, "resolve" | "create" | "update" | "rotate" | "delete")
}
fn fail<T>() -> Result<T, Error> {
    Err(Error::InvalidConfiguration)
}
impl Policy {
    pub fn parse(manifest: &Value, workspace: &str) -> Result<Option<Self>, Error> {
        let Some(raw) = manifest.get("broker") else {
            return Ok(None);
        };
        let service = manifest["id"]
            .as_str()
            .filter(|s| id(s))
            .ok_or(Error::InvalidConfiguration)?;
        if !id(workspace) {
            return fail();
        }
        let d: Declaration =
            serde_json::from_value(raw.clone()).map_err(|_| Error::InvalidConfiguration)?;
        if d.enabled == Some(false)
            || d.imports.len() > 128
            || d.exports.len() > 128
            || d.buckets.len() > 128
        {
            return fail();
        }
        if d.namespace.as_deref().is_some_and(|s| !reference(s)) {
            return fail();
        }
        for bucket in &d.buckets {
            if !reference(&bucket.namespace)
                || bucket.kind.as_deref().is_some_and(|s| {
                    !matches!(s, "service" | "shared" | "global" | "workspace" | "app")
                })
            {
                return fail();
            }
        }
        if let Some(access) = &d.access_policy {
            if access.service_id.as_deref().is_some_and(|s| s != service)
                || access.workspace.as_deref().is_some_and(|s| s != workspace)
                || access.grants.len() > 128
            {
                return fail();
            }
            for g in &access.grants {
                if !reference(&g.namespace)
                    || g.purpose.is_empty()
                    || g.purpose.len() > 1024
                    || g.operations.is_empty()
                    || g.operations.iter().any(|s| !operation(s))
                    || g.refs
                        .as_ref()
                        .is_some_and(|refs| refs.len() > 128 || refs.iter().any(|s| !reference(s)))
                    || g.scope.as_deref().is_some_and(|s| {
                        !matches!(s, "workspace" | "service" | "app" | "shared" | "global")
                    })
                {
                    return fail();
                }
            }
        }
        let allowed = |namespace: &str, reference: &str, operation: &str| {
            d.access_policy.as_ref().is_none_or(|p| {
                p.grants.iter().any(|g| {
                    g.namespace == namespace
                        && g.operations.iter().any(|s| s == operation)
                        && g.refs.as_ref().is_none_or(|refs| {
                            refs.is_empty() || refs.iter().any(|s| s == reference)
                        })
                })
            })
        };
        let mut refs = BTreeSet::new();
        let mut namespaces = BTreeSet::new();
        let mut operations = BTreeSet::new();
        let mut aliases = BTreeSet::new();
        let mut import_refs = BTreeSet::new();
        for import in &d.imports {
            if !import_refs.insert(import.reference.clone())
                || !reference(&import.namespace)
                || !reference(&import.reference)
                || !allowed(&import.namespace, &import.reference, "resolve")
                || import.alias.as_deref().is_some_and(|a| {
                    a.is_empty()
                        || a.len() > 128
                        || !a.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                        || !aliases.insert(a.to_owned())
                })
                || import.on_change.as_ref().is_some_and(|r| {
                    !matches!(r.mode.as_str(), "restart" | "manual" | "none")
                        || r.reason.as_ref().is_some_and(|s| s.len() > 1024)
                })
                || !refs.insert(format!("{}/{}", import.namespace, import.reference))
            {
                return fail();
            }
            namespaces.insert(import.namespace.clone());
            operations.insert("resolve".to_string());
        }
        let mut exports = BTreeSet::new();
        for export in &d.exports {
            if !reference(&export.namespace)
                || !reference(&export.reference)
                || !exports.insert(export.reference.clone())
                || export.source.is_empty()
                || export.source.len() > 32768
            {
                return fail();
            }
        }
        if let Some(w) = &d.writeback {
            if w.allowed_namespaces.is_empty()
                || w.allowed_namespaces.len() > 128
                || w.allowed_namespaces.iter().any(|s| !reference(s))
                || w.allowed_operations.is_empty()
                || w.allowed_operations
                    .iter()
                    .any(|s| !operation(s) || s == "resolve")
                || w.allowed_refs.is_empty()
                || w.allowed_refs.len() > 128
                || w.allowed_refs.iter().any(|s| !reference(s))
                || w.generated_secrets.len() > 128
                || w.audit_reason.as_ref().is_some_and(|s| s.len() > 1024)
            {
                return fail();
            }
            let mut generated = BTreeSet::new();
            for capture in &w.generated_secrets {
                let op = capture.operation.as_deref().unwrap_or("create");
                let export = d
                    .exports
                    .iter()
                    .find(|e| e.reference == capture.reference)
                    .ok_or(Error::InvalidConfiguration)?;
                if !generated.insert(capture.reference.clone())
                    || !w.allowed_refs.contains(&capture.reference)
                    || !w.allowed_namespaces.contains(&export.namespace)
                    || !w.allowed_operations.iter().any(|s| s == op)
                    || !allowed(&export.namespace, &capture.reference, op)
                    || !allowed(&export.namespace, &capture.reference, "resolve")
                    || capture.source != "broker:generate"
                    || export.source != capture.source
                    || op != "create"
                {
                    return fail();
                }
                refs.insert(format!("{}/{}", export.namespace, capture.reference));
                namespaces.insert(export.namespace.clone());
                operations.insert(op.into());
                operations.insert("resolve".into());
            }
            for namespace in &w.allowed_namespaces {
                for reference in &w.allowed_refs {
                    for op in &w.allowed_operations {
                        if !allowed(namespace, reference, op) {
                            return fail();
                        }
                        operations.insert(op.clone());
                    }
                    refs.insert(format!("{namespace}/{reference}"));
                    namespaces.insert(namespace.clone());
                }
            }
        } else if !d.exports.is_empty() {
            return fail();
        }
        if refs.len() > 128
            || namespaces.len() > 128
            || d.exports.iter().any(|e| {
                d.writeback.as_ref().is_none_or(|w| {
                    !w.generated_secrets
                        .iter()
                        .any(|g| g.reference == e.reference)
                })
            })
        {
            return fail();
        }
        Ok(Some(Self {
            service_id: service.into(),
            workspace: workspace.into(),
            imports: d.imports,
            exports: d.exports,
            writeback: d.writeback,
            refs: refs.into_iter().collect(),
            namespaces: namespaces.into_iter().collect(),
            operations: operations.into_iter().collect(),
        }))
    }
    pub fn lease(&self, jti: String, issued_at: String, expires_at: String) -> LeaseRequest {
        LeaseRequest {
            service_id: self.service_id.clone(),
            workspace_id: self.workspace.clone(),
            jti,
            issued_at,
            expires_at,
            allowed_refs: self.refs.clone(),
            allowed_namespaces: self.namespaces.clone(),
            operations: self.operations.clone(),
            transport_binding: None,
        }
    }
    pub fn service_id(&self) -> &str {
        &self.service_id
    }
    pub fn workspace(&self) -> &str {
        &self.workspace
    }
    pub fn imports(&self) -> &[Import] {
        &self.imports
    }
    pub fn exports(&self) -> &[Export] {
        &self.exports
    }
    pub fn writeback(&self) -> Option<&Writeback> {
        self.writeback.as_ref()
    }
    pub fn references(&self) -> &[String] {
        &self.refs
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn policy_binds_service_workspace_grant_and_producer_scope() {
        let mut m = json!({"id":"sample","broker":{"imports":[{"namespace":"services/sample","ref":"token","as":"TOKEN","required":true,"onChange":{"mode":"restart"}}],"accessPolicy":{"serviceId":"sample","workspace":"fixture","grants":[{"namespace":"services/sample","refs":["token"],"operations":["resolve","create"],"purpose":"test"}]},"writeback":{"allowedNamespaces":["services/sample"],"allowedOperations":["create"],"allowedRefs":["token"],"generatedSecrets":[{"ref":"token","source":"broker:generate","required":true}]},"exports":[{"namespace":"services/sample","ref":"token","source":"broker:generate"}]}});
        let p = Policy::parse(&m, "fixture").unwrap().unwrap();
        assert_eq!(p.references(), ["services/sample/token"]);
        assert!(
            p.lease(
                "id".into(),
                "2026-01-01T00:00:00Z".into(),
                "2026-01-01T01:00:00Z".into()
            )
            .arguments()
            .is_ok()
        );
        assert!(Policy::parse(&m, "foreign").is_err());
        m["broker"]["accessPolicy"]["serviceId"] = "other".into();
        assert!(Policy::parse(&m, "fixture").is_err());
        m["broker"]["accessPolicy"]["serviceId"] = "sample".into();
        m["broker"]["writeback"]["allowedRefs"] = json!(["other"]);
        assert!(Policy::parse(&m, "fixture").is_err());
    }
    #[test]
    fn checked_in_sample_compiles_exact_declared_policy() {
        let m: Value = serde_json::from_str(include_str!(
            "../../../services/node-sample-service/service.json"
        ))
        .unwrap();
        let p = Policy::parse(&m, "local-demo").unwrap().unwrap();
        assert_eq!(p.imports.len(), 2);
        assert_eq!(p.writeback.unwrap().generated_secrets.len(), 1);
    }
}
