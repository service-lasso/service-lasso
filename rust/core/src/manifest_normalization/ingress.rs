//! Ingress metadata without proxy or route authority.
use super::{LIMIT, required};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
#[derive(Serialize)]
pub struct IngressMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    ingress: Option<Vec<Entry>>,
}
#[derive(Serialize)]
struct Entry {
    #[serde(skip_serializing_if = "Option::is_none")]
    domain: Option<String>,
    proxy: Proxy,
}
#[derive(Serialize)]
struct Proxy {
    #[serde(rename = "type")]
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    root: Option<String>,
}
fn optional(v: Option<&Value>) -> Result<Option<String>> {
    v.map(|v| required(v).map(str::to_owned)).transpose()
}
/// Partial declaration validation. No proxy or domain is resolved.
pub fn ingress(v: &Value) -> Result<IngressMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(serde_json::to_vec(v)?.len() <= LIMIT, "ingress input limit");
    let ingress = v
        .get("ingress")
        .map(|v| -> Result<Vec<Entry>> {
            let entries = v
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_else(|| std::slice::from_ref(v));
            let mut domains = HashSet::new();
            entries
                .iter()
                .map(|v| {
                    ensure!(v.is_object(), "ingress object required");
                    let domain = optional(v.get("domain"))?;
                    if let Some(domain) = &domain {
                        ensure!(domains.insert(domain.clone()), "duplicate domain");
                    }
                    let proxy = v
                        .get("proxy")
                        .filter(|v| v.is_object())
                        .context("proxy object required")?;
                    let kind = required(proxy.get("type").context("proxy type required")?)?;
                    ensure!(["http", "fastcgi"].contains(&kind), "unknown proxy type");
                    let endpoint = optional(proxy.get("endpoint"))?;
                    let root = optional(proxy.get("root"))?;
                    ensure!(kind != "fastcgi" || root.is_some(), "fastcgi root required");
                    Ok(Entry {
                        domain,
                        proxy: Proxy {
                            kind: kind.into(),
                            endpoint,
                            root,
                        },
                    })
                })
                .collect()
        })
        .transpose()?;
    let out = IngressMetadata { ingress };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "ingress output limit"
    );
    Ok(out)
}
