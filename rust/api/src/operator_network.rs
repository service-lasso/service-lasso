//! Public endpoint rows. Selected addresses establish allocation, not listening.
use lasso_native::runtime::Runtime;
use regex::Regex;
use serde_json::{Value as V, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    sync::LazyLock,
};
use url::Url;

pub(crate) const MAX_ROWS: usize = 4096;
static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)id_token|access_token|refresh_token|client_secret|session_cookie|password|private[_-]?key|Bearer\s+[A-Za-z0-9._~+/-]{24,}|gh[pousr]_[A-Za-z0-9_]{30,}").unwrap()
});
static ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^@?[A-Za-z0-9][A-Za-z0-9._-]*$").unwrap());
static ENDPOINT_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._:-]*$").unwrap());
static CAMEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([a-z0-9])([A-Z])").unwrap());
static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9]+").unwrap());
static PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:[A-Za-z]:[\\/]|/)[^\s,;]+").unwrap());
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:bearer\s+\S+|(?:password|secret|token|credential|cookie|private[_-]?key)\s*[:=]\s*[^\s,;]+|(?:gh[pousr]_|xox[baprs]-)\S+)").unwrap()
});
pub(crate) fn safe(raw: &str) -> bool {
    !PRIVATE.is_match(raw)
}
pub(crate) fn identifier(raw: &str) -> bool {
    raw.len() <= 128 && ID.is_match(raw)
}
pub(crate) fn endpoint_id(raw: &str, ordinal: usize, max: usize) -> String {
    if raw.len() <= max && safe(raw) && ENDPOINT_ID.is_match(raw) {
        raw.into()
    } else {
        format!("~{ordinal}")
    }
}
pub(crate) fn public_text(raw: &str, max: usize) -> String {
    let text: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let text = PATH.replace_all(&text, "[path]");
    let text = SECRET.replace_all(&text, "[masked]");
    let mut result = String::new();
    for c in text.chars() {
        if result.len() + c.len_utf8() > max {
            break;
        }
        result.push(c);
    }
    result
}
fn text(value: &V) -> Option<String> {
    let s = value.as_str()?;
    (s.len() <= 4096 && !s.chars().any(char::is_control)).then(|| s.to_owned())
}
fn optional(value: &V, key: &str) -> Option<Option<String>> {
    match value.get(key) {
        None => Some(None),
        Some(v) => Some(Some(text(v)?)),
    }
}
pub(crate) fn port(value: &V) -> Option<u16> {
    let n = value.as_f64()?;
    (n.is_finite() && n.fract() == 0.0 && (0.0..=65535.0).contains(&n)).then_some(n as u16)
}
pub(crate) fn protocol(raw: Option<&str>) -> Option<&str> {
    raw.filter(|s| matches!(*s, "http" | "https" | "tcp" | "udp"))
}
fn label(raw: &str) -> String {
    SEPARATOR
        .replace_all(&CAMEL.replace_all(raw.trim(), "${1}_${2}"), "_")
        .trim_matches('_')
        .to_ascii_lowercase()
}
#[derive(Clone)]
pub(crate) struct Endpoint {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub protocol: Option<String>,
    pub transport: Option<String>,
    pub bind: Option<String>,
    pub port: Option<u16>,
    pub strategy: Option<String>,
    pub exposure: String,
    pub target: Option<String>,
    pub url: Option<String>,
    pub source: &'static str,
}
fn insert(rows: &mut Vec<Endpoint>, seen: &mut BTreeSet<String>, row: Endpoint) -> Option<()> {
    if rows.len() >= 512 || !seen.insert(row.id.clone()) {
        return None;
    }
    rows.push(row);
    Some(())
}
pub(crate) fn normalize(manifest: &V) -> Option<Vec<Endpoint>> {
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    let mut ports = BTreeMap::new();
    if let Some(values) = manifest.get("ports") {
        let values = values.as_object()?;
        if values.len() > 512 {
            return None;
        }
        for (id, value) in values {
            ports.insert(id.clone(), port(value)?);
        }
    }
    if let Some(values) = manifest.get("endpoints") {
        let values = values.as_array()?;
        if values.len() > 512 {
            return None;
        }
        for value in values {
            value.as_object()?;
            let id = text(&value["id"])?;
            let kind = text(&value["kind"])?;
            if !matches!(kind.as_str(), "network" | "url" | "mount" | "device") {
                return None;
            }
            let exposure = optional(value, "exposure")?.unwrap_or_else(|| "local".into());
            if !matches!(exposure.as_str(), "local" | "lan" | "public") {
                return None;
            }
            let mut default = None;
            let mut strategy = None;
            if let Some(p) = value.get("port") {
                p.as_object()?;
                if let Some(v) = p.get("default") {
                    default = Some(port(v)?);
                }
                strategy = optional(p, "strategy")?.or(optional(p, "policy")?);
            }
            insert(
                &mut rows,
                &mut seen,
                Endpoint {
                    id: id.clone(),
                    label: optional(value, "label")?.unwrap_or_else(|| id.clone()),
                    kind: kind.clone(),
                    protocol: optional(value, "protocol")?,
                    transport: optional(value, "transport")?,
                    bind: optional(value, "bind")?,
                    port: if kind == "network" {
                        ports.get(&id).copied().or(default)
                    } else {
                        None
                    },
                    strategy,
                    exposure,
                    target: optional(value, "target")?,
                    url: optional(value, "url")?,
                    source: "manifest.endpoints",
                },
            )?;
        }
    }
    if let Some(values) = manifest.get("ports") {
        for (id, value) in values.as_object()? {
            if seen.contains(id) {
                continue;
            }
            let p = port(value)?;
            insert(
                &mut rows,
                &mut seen,
                Endpoint {
                    id: id.clone(),
                    label: id.clone(),
                    kind: "network".into(),
                    protocol: Some("tcp".into()),
                    transport: Some("tcp".into()),
                    bind: Some("127.0.0.1".into()),
                    port: Some(p),
                    strategy: Some(if p == 0 { "automatic" } else { "preferred" }.into()),
                    exposure: "local".into(),
                    target: None,
                    url: None,
                    source: "manifest.ports",
                },
            )?;
        }
    }
    if let Some(values) = manifest.get("portmapping") {
        let values = values.as_object()?;
        if values.len() > 512 {
            return None;
        }
        for (name, value) in values {
            let raw = if let Some(s) = value.as_str() {
                s.to_owned()
            } else {
                port(value)?.to_string()
            };
            if raw.len() > 4096 {
                return None;
            }
            let raw = raw.trim();
            if let Some(selector) = raw.strip_prefix("${").and_then(|s| s.strip_suffix('}'))
                && ports.keys().any(|id| {
                    selector.trim()
                        == format!(
                            "{}_PORT",
                            SEPARATOR.replace_all(id.trim(), "_").to_ascii_uppercase()
                        )
                })
            {
                continue;
            }
            let id = label(name);
            if !seen.contains(&id) && !raw.is_empty() && raw.bytes().all(|c| c.is_ascii_digit()) {
                let p = raw.parse::<u16>().ok()?;
                insert(
                    &mut rows,
                    &mut seen,
                    Endpoint {
                        id,
                        label: name.clone(),
                        kind: "network".into(),
                        protocol: Some("tcp".into()),
                        transport: Some("tcp".into()),
                        bind: Some("127.0.0.1".into()),
                        port: Some(p),
                        strategy: Some("preferred".into()),
                        exposure: "local".into(),
                        target: None,
                        url: None,
                        source: "manifest.portmapping",
                    },
                )?;
            }
        }
    }
    if let Some(values) = manifest.get("urls") {
        let values = values.as_array()?;
        if values.len() > 512 {
            return None;
        }
        for value in values {
            let name = text(&value["label"])?;
            let raw = text(&value["url"])?;
            let base = label(&name);
            let mut id = base.clone();
            let mut index = 1;
            while seen.contains(&id) {
                id = if index == 1 {
                    format!("{base}_url")
                } else {
                    format!("{base}_url_{index}")
                };
                index += 1;
            }
            let exposure = match value["kind"].as_str() {
                Some("lan") => "lan",
                Some("public") => "public",
                _ => "local",
            };
            let protocol = if raw.starts_with("https:") {
                Some("https".into())
            } else if raw.starts_with("http:") {
                Some("http".into())
            } else {
                None
            };
            insert(
                &mut rows,
                &mut seen,
                Endpoint {
                    id,
                    label: name,
                    kind: "url".into(),
                    protocol,
                    transport: None,
                    bind: None,
                    port: None,
                    strategy: None,
                    exposure: exposure.into(),
                    target: None,
                    url: Some(raw),
                    source: "manifest.urls",
                },
            )?;
        }
    }
    Some(rows)
}
fn render(raw: &str, id: &str, endpoints: &[Endpoint]) -> Option<String> {
    let mut result = raw.replace("${SERVICE_ID}", id);
    for endpoint in endpoints.iter().filter(|e| e.kind == "network") {
        if let Some(port) = endpoint.port.filter(|p| *p > 0) {
            let selector = format!(
                "{}_PORT",
                SEPARATOR
                    .replace_all(endpoint.id.trim(), "_")
                    .to_ascii_uppercase()
            );
            result = result.replace(&format!("${{{selector}}}"), &port.to_string());
        }
    }
    (!result.contains("${") && result.len() <= 8192).then_some(result)
}
fn resolved_url(endpoint: &Endpoint, id: &str, endpoints: &[Endpoint]) -> Option<Option<String>> {
    let endpoint = if endpoint.url.is_none() {
        endpoint
            .target
            .as_ref()
            .and_then(|target| endpoints.iter().find(|e| &e.id == target))
            .unwrap_or(endpoint)
    } else {
        endpoint
    };
    if let Some(raw) = &endpoint.url {
        return Some(Some(render(raw, id, endpoints)?));
    }
    Some(endpoint.port.filter(|p| *p > 0).map(|port| {
        format!(
            "{}://{}:{port}/",
            match endpoint.protocol.as_deref() {
                Some("http") => "http",
                Some("https") => "https",
                _ => "tcp",
            },
            endpoint.bind.as_deref().unwrap_or("127.0.0.1")
        )
    }))
}
pub(crate) fn bounded(rows: Vec<V>) -> Option<Vec<V>> {
    if rows.len() > MAX_ROWS
        || rows
            .iter()
            .any(|r| serde_json::to_vec(r).map_or(true, |b| b.len() > 8192))
        || serde_json::to_vec(&rows).ok()?.len() > 4 * 1024 * 1024
    {
        return None;
    }
    Some(rows)
}
pub fn project(
    id: &str,
    manifest: &V,
    running: bool,
    allocated: &BTreeMap<String, u16>,
    ordinal: usize,
) -> Option<Vec<V>> {
    if !identifier(id) {
        return None;
    }
    let mut endpoints = normalize(manifest)?;
    if let Some(values) = manifest.get("portmapping") {
        for value in values.as_object()?.values() {
            if let Some(raw) = value.as_str() {
                render(raw, id, &endpoints)?;
            }
        }
    }
    if manifest["healthcheck"]["type"] == "http" {
        if endpoints.len() >= 512 {
            return None;
        }
        endpoints.push(Endpoint {
            id: "health".into(),
            label: "health".into(),
            kind: "health".into(),
            protocol: None,
            transport: None,
            bind: None,
            port: None,
            strategy: None,
            exposure: "local".into(),
            target: None,
            url: Some(text(&manifest["healthcheck"]["url"])?),
            source: "healthcheck",
        });
    }
    let mut result = Vec::new();
    for (index, endpoint) in endpoints.iter().enumerate() {
        let mut proto = endpoint
            .protocol
            .as_deref()
            .or(endpoint.transport.as_deref())
            .map(str::to_owned);
        let mut p = endpoint.port.filter(|p| *p > 0);
        if let Some(raw) = resolved_url(endpoint, id, &endpoints)?
            && let Ok(url) = Url::parse(&raw)
        {
            if proto.is_none() {
                proto = Some(url.scheme().into());
            }
            if p.is_none() {
                p = url.port().or(match proto.as_deref() {
                    Some("https") => Some(443),
                    Some("http") => Some(80),
                    _ => None,
                });
            }
        }
        let eid = endpoint_id(&endpoint.id, index, 128);
        let allocation_id = if endpoint.kind == "network" {
            Some(&endpoint.id)
        } else {
            endpoint.target.as_ref()
        };
        let selected = running
            && p.is_some()
            && allocation_id.is_some_and(|id| {
                endpoints
                    .iter()
                    .any(|e| &e.id == id && e.kind == "network" && e.port == p)
                    && allocated.get(id).copied() == p
            });
        let label = if eid.starts_with('~') || !safe(&endpoint.label) {
            "Endpoint".into()
        } else {
            public_text(&endpoint.label, 128)
        };
        result.push(json!({"rowId":format!("network-{ordinal}-{index}"),"serviceId":id,"endpointId":eid,"label":label,"kind":endpoint.kind,"protocol":protocol(proto.as_deref()),"port":p,"exposure":endpoint.exposure,"source":endpoint.source,"allocated":selected,"availability":{"supported":true,"available":selected,"reasonCode":if selected{V::Null}else{json!("dependency_blocked")}}}));
    }
    bounded(result)
}
// Native Config stores network endpoints in declaration order, before legacy
// ports. Preserve that identity; matching by numeric port is ambiguous.
fn selected_manifest(manifest: &V, owned: &[SocketAddr]) -> Option<V> {
    let mut projected = manifest.clone();
    let Some(endpoints) = projected.get_mut("endpoints") else {
        return Some(projected);
    };
    for (index, endpoint) in endpoints
        .as_array_mut()?
        .iter_mut()
        .filter(|e| e["kind"] == "network")
        .enumerate()
    {
        let selected = owned.get(index)?;
        let bind: std::net::IpAddr = endpoint["bind"].as_str()?.parse().ok()?;
        if selected.ip() != bind || selected.port() == 0 {
            return None;
        }
        let preferred = port(&endpoint["port"]["default"])?;
        if let Some(range) = endpoint["port"].get("range") {
            let values = range.as_object()?;
            let (start, end) = (port(&range["start"])?, port(&range["end"])?);
            if values.len() != 2
                || start == 0
                || !(start..=end).contains(&preferred)
                || !(start..=end).contains(&selected.port())
            {
                return None;
            }
        } else if selected.port() != preferred {
            return None;
        }
        endpoint["port"]["default"] = selected.port().into();
    }
    Some(projected)
}
pub fn rows(rt: &Runtime, services: &[V]) -> Option<Vec<V>> {
    let mut result = Vec::new();
    if services.len() != rt.inventory.services.len() {
        return None;
    }
    for (ordinal, (id, manifest)) in rt.inventory.services.iter().enumerate() {
        let mut matches = services.iter().filter(|s| s["id"] == id.as_str());
        let service = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        let running = service["lifecycle"]["running"].as_bool()?;
        // Reject conflicting original declarations before projecting a live choice.
        normalize(manifest)?;
        let projected = if running {
            selected_manifest(manifest, rt.owned_network_ports(id)?)?
        } else {
            manifest.clone()
        };
        let endpoints = normalize(&projected)?;
        let mut allocated = BTreeMap::new();
        if running {
            let owned = rt.owned_network_ports(id)?;
            for e in endpoints.iter().filter(|e| e.kind == "network") {
                if let Some(explicit) = manifest["endpoints"]
                    .as_array()
                    .and_then(|a| a.iter().find(|v| v["id"] == e.id))
                    .and_then(|v| v["port"]["default"].as_u64())
                    && manifest["ports"]
                        .get(&e.id)
                        .and_then(V::as_u64)
                        .is_some_and(|p| p != explicit)
                {
                    return None;
                }
                if let Some(p) = e.port.filter(|p| *p > 0) {
                    let address: SocketAddr =
                        format!("{}:{p}", e.bind.as_deref().unwrap_or("127.0.0.1"))
                            .parse()
                            .ok()?;
                    if owned.contains(&address) {
                        allocated.insert(e.id.clone(), p);
                    }
                }
            }
        }
        result.extend(project(id, &projected, running, &allocated, ordinal)?);
        if result.len() > MAX_ROWS {
            return None;
        }
    }
    bounded(result)
}

#[cfg(test)]
mod selected_tests {
    use super::*;
    #[test]
    fn ordered_range_selection_preserves_identity_and_rejects_foreign_choices() {
        let manifest = json!({"endpoints":[
            {"id":"first","kind":"network","bind":"127.0.0.1","port":{"default":8010,"range":{"start":8009,"end":8010}}},
            {"id":"second","kind":"network","bind":"127.0.0.1","port":{"default":8020,"range":{"start":8019,"end":8020}}}
        ]});
        let addresses = |a, b| {
            [
                SocketAddr::from(([127, 0, 0, 1], a)),
                SocketAddr::from(([127, 0, 0, 1], b)),
            ]
        };
        let selected = selected_manifest(&manifest, &addresses(8009, 8019)).unwrap();
        assert_eq!(selected["endpoints"][0]["port"]["default"], 8009);
        assert_eq!(selected["endpoints"][1]["port"]["default"], 8019);
        assert_eq!(manifest["endpoints"][0]["port"]["default"], 8010);
        assert!(selected_manifest(&manifest, &addresses(8019, 8009)).is_none());
        assert!(selected_manifest(&manifest, &addresses(8008, 8019)).is_none());
        assert!(selected_manifest(&manifest, &addresses(8009, 8019)[..1]).is_none());
        let mut fixed = manifest.clone();
        fixed["endpoints"][0]["port"]
            .as_object_mut()
            .unwrap()
            .remove("range");
        assert!(selected_manifest(&fixed, &addresses(8009, 8019)).is_none());
        assert!(selected_manifest(&fixed, &addresses(8010, 8019)).is_some());
    }
}
