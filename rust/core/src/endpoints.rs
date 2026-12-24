//! Local allocation projection. The supervisor holds every selected port before launch.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
};
type Variables = BTreeMap<String, String>;
pub struct Allocation {
    pub variables: Variables,
    pub ports: Vec<SocketAddr>,
}
fn field<'a>(e: &'a Value, key: &str) -> Result<&'a str> {
    e[key]
        .as_str()
        .filter(|v| !v.is_empty() && v.len() <= 2048 && !v.chars().any(char::is_control))
        .context("invalid endpoint field")
}
pub fn allocate(v: &Value) -> Result<Allocation> {
    let mut variables = Variables::new();
    let mut ports = Vec::new();
    let mut ids = BTreeSet::new();
    let Some(entries) = v.get("endpoints") else {
        return Ok(Allocation { variables, ports });
    };
    let entries = entries.as_array().context("invalid endpoints")?;
    ensure!(entries.len() <= 128, "endpoint limit");
    for e in entries {
        let id = field(e, "id")?;
        ensure!(
            id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                && ids.insert(id),
            "invalid endpoint id"
        );
        ensure!(
            e["exposure"] == "local" && matches!(field(e, "kind")?, "network" | "url"),
            "unsupported endpoint"
        );
        for k in ["id", "kind", "label", "exposure"] {
            let value = field(e, k)?;
            ensure!(!value.contains("${"), "unresolved endpoint");
            variables.insert(format!("endpoint.{id}.{k}"), value.into());
        }
        if e["kind"] == "url" {
            continue;
        }
        let protocol = field(e, "protocol")?;
        ensure!(
            e["bind"] == "127.0.0.1"
                && e["transport"] == "tcp"
                && e["direction"] == "inbound"
                && matches!(protocol, "tcp" | "http" | "https")
                && e["port"]["strategy"] == "preferred",
            "unsupported network allocation"
        );
        let n = e["port"]["default"]
            .as_u64()
            .filter(|n| (1..=65535).contains(n))
            .context("invalid endpoint port")?;
        let addr = SocketAddr::from(([127, 0, 0, 1], n as u16));
        ensure!(!ports.contains(&addr), "duplicate endpoint port");
        ports.push(addr);
        for (k, value) in [
            ("host", "127.0.0.1".into()),
            ("bind", "127.0.0.1".into()),
            ("port", n.to_string()),
            ("protocol", protocol.to_owned()),
            ("transport", "tcp".into()),
            ("url", format!("{protocol}://{addr}/")),
        ] {
            variables.insert(format!("endpoint.{id}.{k}"), value);
        }
    }
    for e in entries.iter().filter(|e| e["kind"] == "url") {
        let id = field(e, "id")?;
        let target = field(e, "target")?;
        let prefix = format!("endpoint.{target}");
        ensure!(
            variables
                .get(&format!("{prefix}.kind"))
                .is_some_and(|v| v == "network"),
            "unknown network endpoint"
        );
        let protocol = &variables[&format!("{prefix}.protocol")];
        let port = &variables[&format!("{prefix}.port")];
        let url = field(e, "url")?
            .replace(&format!("${{{prefix}.bind}}"), "127.0.0.1")
            .replace(&format!("${{{prefix}.port}}"), port);
        let origin = format!("{protocol}://127.0.0.1:{port}");
        ensure!(
            matches!(protocol.as_str(), "https" | "http")
                && (url == origin || url.starts_with(&format!("{origin}/")))
                && !url.contains("${")
                && !url.contains(['\\', '?', '#']),
            "invalid local endpoint URL"
        );
        variables.insert(format!("endpoint.{id}.target"), target.into());
        variables.insert(format!("endpoint.{id}.url"), url);
    }
    Ok(Allocation { variables, ports })
}
