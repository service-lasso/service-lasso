//! Configured route intent. No proxy, listener or reachability observation.
use super::operator_network::{
    bounded, endpoint_id, identifier, normalize, protocol, public_text, safe,
};
use lasso_native::runtime::Runtime;
use regex::Regex;
use serde_json::{Value as V, json};
use std::sync::LazyLock;
use url::Url;

static RESOURCE: LazyLock<Regex> = LazyLock::new(|| Regex::new("[^a-z0-9-]+").unwrap());
pub fn project(id: &str, manifest: &V, running: bool, ordinal: usize) -> Option<Vec<V>> {
    if !identifier(id) {
        return None;
    }
    let mut result = Vec::new();
    for (index, e) in normalize(manifest)?.iter().enumerate() {
        let hidden = !safe(id) || !safe(&e.id);
        let sid = if safe(id) { id } else { "redacted-service-id" };
        let eid = if hidden {
            format!("~{index}")
        } else {
            endpoint_id(&e.id, index, 128)
        };
        let label = if eid.starts_with('~') || !safe(&e.label) {
            "Endpoint".into()
        } else {
            public_text(&e.label, 128)
        };
        let mut port = None;
        let mut proto = None;
        let mut traefik = V::Null;
        let (provider, config, state) = match e.kind.as_str() {
            "network" => {
                let p = e
                    .protocol
                    .as_deref()
                    .or(e.transport.as_deref())
                    .unwrap_or("tcp");
                proto = protocol(Some(p));
                port = e.port.filter(|p| *p > 0);
                if port.is_none() {
                    if e.strategy.as_deref() == Some("automatic") {
                        ("unavailable", "runtime-default", "pending")
                    } else {
                        ("unavailable", "unavailable", "unavailable")
                    }
                } else if e.exposure != "local" && !matches!(p, "http" | "https") {
                    ("unsupported", "service-manifest", "degraded")
                } else {
                    if matches!(p, "http" | "https") {
                        let raw = format!("{id}-{}", e.id).trim().to_ascii_lowercase();
                        let resource = RESOURCE.replace_all(raw.trim_start_matches('@'), "-");
                        let resource = resource.trim_matches('-');
                        let resource = if resource.is_empty() {
                            "route"
                        } else {
                            resource
                        };
                        let router = if hidden {
                            format!("~{index}")
                        } else {
                            endpoint_id(&format!("{resource}-servicelasso-local"), index, 300)
                        };
                        let service = if hidden {
                            format!("~{index}")
                        } else {
                            endpoint_id(&format!("{resource}-backend"), index, 300)
                        };
                        traefik = json!({"routerName":router,"serviceName":service,"tls":"enabled","entryPoints":["websecure"]});
                    }
                    if !traefik.is_null() && e.exposure != "local" {
                        ("traefik", "generated-config", "active")
                    } else {
                        ("service-lasso-runtime", "service-manifest", "active")
                    }
                }
            }
            "url" => {
                if let Some(raw) = e.url.as_deref().filter(|s| !s.is_empty()) {
                    if safe(raw) {
                        if let Ok(url) = Url::parse(raw) {
                            // Keep the parsed URL local; only its protocol crosses the projection.
                            match url.scheme() {
                                "http" => proto = Some("http"),
                                "https" => proto = Some("https"),
                                "tcp" => proto = Some("tcp"),
                                "udp" => proto = Some("udp"),
                                _ => (),
                            }
                            ("service-lasso-runtime", "service-manifest", "active")
                        } else {
                            ("unavailable", "invalid", "invalid")
                        }
                    } else {
                        ("unavailable", "invalid", "invalid")
                    }
                } else {
                    ("unavailable", "unavailable", "unavailable")
                }
            }
            _ => ("unsupported", "service-manifest", "unknown"),
        };
        result.push(json!({"rowId":format!("route-{ordinal}-{index}"),"serviceId":sid,"endpointId":eid,"label":label,"kind":e.kind,
            "provider":provider,"configSource":config,"state":state,"protocol":proto,"port":port,"exposure":e.exposure,
            "runtimeRunning":running,"intentOnly":!traefik.is_null(),"traefik":traefik}));
    }
    bounded(result)
}
pub fn rows(rt: &Runtime, services: &[V]) -> Option<Vec<V>> {
    if services.len() != rt.inventory.services.len() {
        return None;
    }
    let mut result = Vec::new();
    for (ordinal, (id, manifest)) in rt.inventory.services.iter().enumerate() {
        let mut matches = services.iter().filter(|s| s["id"] == id.as_str());
        let service = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        result.extend(project(
            id,
            manifest,
            service["lifecycle"]["running"].as_bool()?,
            ordinal,
        )?);
        if result.len() > super::operator_network::MAX_ROWS {
            return None;
        }
    }
    bounded(result)
}
