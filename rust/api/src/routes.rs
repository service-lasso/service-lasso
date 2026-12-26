//! Pure endpoint projection. Raw URL inputs never cross the policy pipe.
use regex::Regex;
use serde_json::{Map, Value as V, json};
use std::sync::LazyLock;
use url::{Position, Url};

static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)id_token|access_token|refresh_token|client_secret|session_cookie|password|private[_-]?key|Bearer\s+[A-Za-z0-9._~+/-]{24,}|gh[pousr]_[A-Za-z0-9_]{30,}").unwrap()
});
static CAMEL: LazyLock<Regex> = LazyLock::new(|| Regex::new("([a-z0-9])([A-Z])").unwrap());
static SEP: LazyLock<Regex> = LazyLock::new(|| Regex::new("[^a-zA-Z0-9]+").unwrap());
static DNS: LazyLock<Regex> = LazyLock::new(|| Regex::new("[^a-z0-9-]+").unwrap());
fn label(name: &str) -> String {
    SEP.replace_all(&CAMEL.replace_all(name.trim(), "${1}_${2}"), "_")
        .trim_matches('_')
        .to_ascii_lowercase()
}
fn safe<'a>(s: &'a str, fallback: &'a str) -> &'a str {
    if PRIVATE.is_match(s) || s.chars().any(char::is_control) || s.len() > 4096 {
        fallback
    } else {
        s
    }
}
fn describe(
    route: &mut V,
    provider: &str,
    source: &str,
    state: &str,
    action: &str,
    diagnostic: Option<&str>,
) {
    route["provider"] = json!(provider);
    route["configSource"] = json!(source);
    route["state"] = json!(state);
    route["nextAction"] = json!(action);
    route["diagnostics"] = json!(diagnostic.into_iter().collect::<Vec<_>>());
}
fn static_url(route: &mut V, raw: &str) {
    let problem = if raw.is_empty() {
        "Manifest URL route has no URL."
    } else if PRIVATE.is_match(raw) {
        "Manifest URL route contains secret-like material and was not serialized."
    } else if let Ok(url) = Url::parse(raw)
        && matches!(url.scheme(), "http" | "https")
    {
        let prefix = url.path().split('/').find(|s| !s.is_empty()).unwrap_or("");
        route["target"] = json!({"protocol":url.scheme(),"host":safe(&url[Position::BeforeHost..Position::AfterPort],"redacted-host"),"path":safe(url.path(),"/"),"pathPrefix":safe(&format!("/{prefix}"),"/")});
        describe(
            route,
            "service-lasso-runtime",
            "service-manifest",
            "active",
            "Use this manifest URL as a metadata route; no Traefik config is generated for static URL entries.",
            None,
        );
        return;
    } else {
        "Manifest URL route is not a valid URL."
    };
    if raw.is_empty() {
        describe(
            route,
            "unavailable",
            "unavailable",
            "unavailable",
            "Add a URL or target endpoint to the service manifest route declaration.",
            Some(problem),
        );
    } else {
        describe(
            route,
            "unavailable",
            "invalid",
            "invalid",
            "Replace the route URL with metadata-only host/path information before exposing it.",
            Some(problem),
        );
    }
}
fn network(route: &mut V, entry: &V, port: Option<&V>) {
    let protocol = entry["protocol"]
        .as_str()
        .or(entry["transport"].as_str())
        .unwrap_or("tcp");
    let protocol = safe(protocol, "tcp");
    let bind = safe(entry["bind"].as_str().unwrap_or("127.0.0.1"), "127.0.0.1");
    route["target"] = json!({"protocol":protocol,"bind":bind});
    let exposed = route["exposure"] != "local";
    let http = matches!(protocol, "http" | "https");
    if let Some(p) = port.and_then(V::as_i64) {
        route["target"]["port"] = json!(p);
    }
    if !port
        .and_then(V::as_u64)
        .is_some_and(|p| (1..=65535).contains(&p))
    {
        if entry["port"]
            .get("strategy")
            .unwrap_or(&entry["port"]["policy"])
            == "automatic"
        {
            describe(
                route,
                "unavailable",
                "runtime-default",
                "pending",
                "Start or prepare the service so Service Lasso can allocate the endpoint port.",
                Some("Route is waiting for runtime port negotiation."),
            );
        } else {
            describe(
                route,
                "unavailable",
                "unavailable",
                "unavailable",
                "Add a valid service manifest endpoint port or runtime port reservation.",
                Some("Route has no usable target port."),
            );
        }
        return;
    }
    if exposed && !http {
        describe(
            route,
            "unsupported",
            "service-manifest",
            "degraded",
            "Expose a HTTP/HTTPS endpoint or keep this endpoint runtime-local.",
            Some("Traefik route metadata is available only for HTTP and HTTPS endpoints."),
        );
        return;
    }
    if http {
        let raw = format!(
            "{}-{}",
            route["serviceId"].as_str().unwrap(),
            route["endpoint"]["id"].as_str().unwrap()
        )
        .to_ascii_lowercase();
        let app = DNS.replace_all(raw.trim_start_matches('@'), "-");
        let app = app.trim_matches('-');
        route["traefik"] = json!({"routerName":format!("{app}-servicelasso-local"),"serviceName":format!("{app}-backend"),"middlewareNames":["servicelasso-strip-spoofed-identity","servicelasso-forward-auth"],"entryPoints":["websecure"],"tls":"enabled","rule":format!("Host(\x60{app}.servicelasso.localhost\x60)")});
    }
    if exposed {
        describe(
            route,
            "traefik",
            "generated-config",
            "active",
            "Publish the generated Traefik route config when proxy deployment is enabled.",
            None,
        );
    } else {
        describe(
            route,
            "service-lasso-runtime",
            "service-manifest",
            "active",
            "Use the runtime-local endpoint directly or opt into Traefik exposure in the service manifest.",
            None,
        );
    }
}
pub fn project(id: &str, name: &str, m: &V) -> Option<V> {
    let mut endpoints = Map::new();
    if let Some(items) = m.get("endpoints") {
        for e in items.as_array()? {
            let key = e["id"].as_str()?;
            let mut item = e.clone();
            item["source"] = json!("manifest.endpoints");
            endpoints.insert(key.to_owned(), item);
        }
    }
    if let Some(ports) = m.get("ports") {
        for (key, value) in ports.as_object()? {
            endpoints.entry(key).or_insert_with(||json!({"kind":"network","source":"manifest.ports","port":{"strategy":if value==0{"automatic"}else{"preferred"}}}));
        }
    }
    if let Some(mapping) = m.get("portmapping") {
        for (name, v) in mapping.as_object()? {
            let raw = v
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| v.to_string());
            if !raw.trim().is_empty() && raw.trim().bytes().all(|c| c.is_ascii_digit()) {
                let p = raw.trim().parse::<u64>().ok()?;
                endpoints.entry(label(name)).or_insert_with(||json!({"kind":"network","label":name,"source":"manifest.portmapping","port":{"default":p}}));
            }
        }
    }
    if let Some(urls) = m.get("urls") {
        for entry in urls.as_array()? {
            let name = entry["label"].as_str()?;
            let base = label(name);
            let mut key = base.clone();
            let mut index = 1;
            while endpoints.contains_key(&key) {
                key = if index == 1 {
                    format!("{base}_url")
                } else {
                    format!("{base}_url_{index}")
                };
                index += 1;
            }
            let exposure = match entry["kind"].as_str() {
                Some("public") => "public",
                Some("lan") => "lan",
                _ => "local",
            };
            endpoints.insert(key,json!({"label":name,"kind":"url","source":"manifest.urls","url":entry["url"],"exposure":exposure}));
        }
    }
    if endpoints.len() > 512 {
        return None;
    }
    let mut routes = vec![];
    for (key, entry) in endpoints {
        let kind = entry["kind"].as_str()?;
        let label = safe(entry["label"].as_str().unwrap_or(&key), "redacted endpoint");
        let exposure = safe(entry["exposure"].as_str().unwrap_or("local"), "local");
        let mut route = json!({"serviceId":safe(id,"redacted-service-id"),"serviceName":safe(name,"redacted-service"),"endpoint":{"id":safe(&key,"redacted-endpoint"),"label":label,"kind":safe(kind,"unknown"),"source":entry["source"]},"exposure":exposure,"target":{},"traefik":null});
        match kind {
            "network" => network(
                &mut route,
                &entry,
                m["ports"].get(&key).or(entry["port"].get("default")),
            ),
            "url" => static_url(&mut route, entry["url"].as_str().unwrap_or("")),
            _ => describe(
                &mut route,
                "unsupported",
                "service-manifest",
                "unknown",
                "Use network or URL endpoints for operator-visible route metadata.",
                Some("This endpoint kind does not produce runtime route metadata."),
            ),
        }
        routes.push(route);
    }
    Some(V::Array(routes))
}
