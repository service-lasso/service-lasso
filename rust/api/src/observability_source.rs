//! Supervisor-owned metadata only. Never serialize manifests or state wholesale.
use anyhow::Result;
use chrono::Utc;
use lasso_native::runtime::Runtime;
use regex::Regex;
use serde_json::{Map, Value as V, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};
use url::Url;

static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)password|token|secret|credential|session_cookie|private[_-]?key|authorization|bearer\s|gh[pousr]_[A-Za-z0-9_]{30,}").unwrap()
});
static CAMEL: LazyLock<Regex> = LazyLock::new(|| Regex::new("([a-z0-9])([A-Z])").unwrap());
static SEP: LazyLock<Regex> = LazyLock::new(|| Regex::new("[^A-Za-z0-9]+").unwrap());
fn text(value: &str) -> Option<&str> {
    (!value.is_empty()
        && value.len() <= 256
        && !matches!(value, "." | "..")
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        && !(value.as_bytes().get(1) == Some(&b':') && value.as_bytes()[0].is_ascii_alphabetic())
        && !PRIVATE.is_match(value))
    .then_some(value)
}
fn service_id(value: &str) -> Option<&str> {
    if value == "@secretsbroker" {
        Some(value)
    } else {
        text(value)
    }
}
fn label(value: &str) -> String {
    SEP.replace_all(&CAMEL.replace_all(value.trim(), "${1}_${2}"), "_")
        .trim_matches('_')
        .to_ascii_lowercase()
}
fn url(raw: &str) -> Option<String> {
    if raw.len() > 4096 || raw.chars().any(char::is_control) || PRIVATE.is_match(raw) {
        return None;
    }
    let parsed = Url::parse(raw).ok()?;
    if !matches!(parsed.scheme(), "http" | "https" | "tcp")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.host_str().is_none()
    {
        return None;
    }
    Some(raw.into())
}
fn bind(value: &str) -> bool {
    value == "localhost" || value.parse::<std::net::IpAddr>().is_ok()
}
const MAX_TEXT: usize = 4096;
const MAX_ENDPOINTS: usize = 512;
const MAX_SELECTORS: usize = 2048;
fn array(value: &V) -> Option<&[V]> {
    let values = value.as_array()?;
    (values.len() <= MAX_ENDPOINTS).then_some(values.as_slice())
}
fn object(value: &V) -> Option<&Map<String, V>> {
    let values = value.as_object()?;
    (values.len() <= MAX_ENDPOINTS).then_some(values)
}
fn put_selector(values: &mut BTreeMap<String, String>, key: String, value: String) -> Option<()> {
    if key.len() > 320
        || value.len() > MAX_TEXT
        || (values.len() >= MAX_SELECTORS && !values.contains_key(&key))
    {
        return None;
    }
    values.insert(key, value);
    Some(())
}
fn selectors(manifest: &V, ports: &Map<String, V>) -> Option<BTreeMap<String, String>> {
    if ports.len() > MAX_ENDPOINTS {
        return None;
    }
    let mut selectors = BTreeMap::new();
    for (name, port) in ports {
        let port = port.as_u64()?.to_string();
        put_selector(
            &mut selectors,
            format!("endpoint.{name}.port"),
            port.clone(),
        )?;
        put_selector(
            &mut selectors,
            format!("endpoint.{name}.bind"),
            "127.0.0.1".into(),
        )?;
        put_selector(
            &mut selectors,
            format!(
                "{}_PORT",
                SEP.replace_all(name.trim(), "_").to_ascii_uppercase()
            ),
            port,
        )?;
    }
    if let Some(items) = manifest.get("endpoints") {
        for endpoint in array(items)? {
            if endpoint["kind"] != "network" {
                continue;
            }
            let id = text(endpoint["id"].as_str()?)?;
            let address = match endpoint.get("bind") {
                Some(value) => text(value.as_str()?)?,
                None => "127.0.0.1",
            };
            if !bind(address) {
                return None;
            }
            put_selector(
                &mut selectors,
                format!("endpoint.{id}.bind"),
                address.into(),
            )?;
            if let Some(port) = ports.get(id).or(endpoint["port"].get("default")) {
                let port = port.as_u64()?;
                if port > 65535 {
                    return None;
                }
                put_selector(
                    &mut selectors,
                    format!("endpoint.{id}.port"),
                    port.to_string(),
                )?;
            }
        }
    }
    Some(selectors)
}
fn render(raw: &str, id: &str, endpoints: &BTreeMap<String, String>) -> Option<String> {
    if raw.len() > MAX_TEXT || id.len() > 256 || endpoints.len() > MAX_SELECTORS {
        return None;
    }
    let mut value = String::with_capacity(raw.len());
    let mut remaining = raw;
    let append = |value: &mut String, part: &str| -> Option<()> {
        if value.len().checked_add(part.len())? > MAX_TEXT {
            return None;
        }
        value.push_str(part);
        Some(())
    };
    while let Some(start) = remaining.find("${") {
        append(&mut value, &remaining[..start])?;
        let after = &remaining[start + 2..];
        let end = after.find('}')?;
        let selector = &after[..end];
        if selector.len() > 320 {
            return None;
        }
        let replacement = if selector == "SERVICE_ID" {
            id
        } else {
            endpoints.get(selector)?.as_str()
        };
        append(&mut value, replacement)?;
        remaining = &after[end + 1..];
    }
    append(&mut value, remaining)?;
    (!value.contains("${")).then_some(value)
}
fn append(endpoints: &mut Vec<V>, seen: &mut BTreeSet<String>, row: V) -> Option<()> {
    let id = text(row["id"].as_str()?)?;
    if !seen.insert(id.into()) || endpoints.len() >= MAX_ENDPOINTS {
        return None;
    }
    endpoints.push(row);
    Some(())
}
pub fn network(id: &str, manifest: &V) -> Option<V> {
    // This exact catalog identity is public; the exception never applies to
    // labels, port names, URL inputs or other free-form fields.
    service_id(id)?;
    let ports = manifest
        .get("ports")
        .map(object)
        .unwrap_or(Some(&Map::new()))?
        .clone();
    for (name, port) in &ports {
        text(name)?;
        if port.as_u64()? > 65535 {
            return None;
        }
    }
    let public_selectors = selectors(manifest, &ports)?;
    let mut endpoints = Vec::new();
    let mut seen = BTreeSet::new();
    if let Some(items) = manifest.get("endpoints") {
        for entry in array(items)? {
            let endpoint_id = text(entry["id"].as_str()?)?;
            let kind = text(entry["kind"].as_str()?)?;
            if !matches!(kind, "network" | "url") {
                return None;
            }
            let display = match entry.get("label") {
                Some(value) => text(value.as_str()?)?,
                None => endpoint_id,
            };
            let mut row =
                json!({"id":endpoint_id,"label":display,"kind":kind,"source":"manifest.endpoints"});
            for key in ["bind", "protocol", "transport", "exposure", "target"] {
                if let Some(value) = entry.get(key) {
                    let value = text(value.as_str()?)?;
                    let allowed = match key {
                        "bind" => bind(value),
                        "protocol" => matches!(value, "http" | "https" | "tcp" | "udp"),
                        "transport" => matches!(value, "tcp" | "udp"),
                        "exposure" => matches!(value, "local" | "lan" | "public"),
                        _ => true,
                    };
                    if !allowed {
                        return None;
                    }
                    row[key] = json!(value);
                }
            }
            if let Some(raw) = entry.get("url") {
                row["url"] = json!(url(&render(raw.as_str()?, id, &public_selectors)?)?);
            }
            if kind == "network"
                && let Some(port) = ports.get(endpoint_id).or(entry["port"].get("default"))
            {
                if port.as_u64()? > 65535 {
                    return None;
                }
                row["port"] = port.clone();
            }
            append(&mut endpoints, &mut seen, row)?;
        }
    }
    for (name, port) in &ports {
        if !seen.contains(name) {
            append(
                &mut endpoints,
                &mut seen,
                json!({"id":name,"label":name,"kind":"network","bind":"127.0.0.1","port":port,"protocol":"tcp","transport":"tcp","exposure":"local","source":"manifest.ports"}),
            )?;
        }
    }
    let mut mapping = Map::new();
    if let Some(items) = manifest.get("portmapping") {
        for (name, value) in object(items)? {
            text(name)?;
            let raw = if let Some(value) = value.as_str() {
                if value.len() > MAX_TEXT {
                    return None;
                }
                value.to_owned()
            } else {
                value.as_u64()?.to_string()
            };
            let rendered = render(&raw, id, &public_selectors)?;
            text(&rendered)?;
            mapping.insert(name.clone(), json!(rendered));
            if raw.trim().starts_with("${") && raw.trim().ends_with('}') {
                continue;
            }
            let endpoint_id = label(name);
            if !seen.contains(&endpoint_id) && raw.trim().bytes().all(|b| b.is_ascii_digit()) {
                let port = raw.trim().parse::<u16>().ok()?;
                append(
                    &mut endpoints,
                    &mut seen,
                    json!({"id":endpoint_id,"label":name,"kind":"network","bind":"127.0.0.1","port":port,"protocol":"tcp","transport":"tcp","exposure":"local","source":"manifest.portmapping"}),
                )?;
            }
        }
    }
    if let Some(items) = manifest.get("urls") {
        for entry in array(items)? {
            let name = text(entry["label"].as_str()?)?;
            let base = label(name);
            let mut key = base.clone();
            let mut index = 1;
            while seen.contains(&key) {
                key = if index == 1 {
                    format!("{base}_url")
                } else {
                    format!("{base}_url_{index}")
                };
                index += 1;
            }
            let raw = url(&render(entry["url"].as_str()?, id, &public_selectors)?)?;
            let mut row = json!({"id":key,"label":name,"kind":"url","url":raw,"exposure":match entry["kind"].as_str(){Some("lan")=>"lan",Some("public")=>"public",_=>"local"},"source":"manifest.urls"});
            if raw.starts_with("https:") {
                row["protocol"] = json!("https");
            } else if raw.starts_with("http:") {
                row["protocol"] = json!("http");
            }
            append(&mut endpoints, &mut seen, row)?;
        }
    }
    for row in &mut endpoints {
        if row.get("url").is_none()
            && let Some(port) = row["port"].as_u64()
        {
            let protocol = match row["protocol"].as_str() {
                Some("http") => "http",
                Some("https") => "https",
                _ => "tcp",
            };
            let bind = row["bind"].as_str().unwrap_or("127.0.0.1");
            row["url"] = json!(url(&format!("{protocol}://{bind}:{port}/"))?);
        }
    }
    let urls: Map<String, V> = endpoints
        .iter()
        .filter_map(|row| Some((row["id"].as_str()?.into(), row.get("url")?.clone())))
        .collect();
    for row in &mut endpoints {
        if row.get("url").is_none()
            && let Some(target) = row["target"].as_str()
            && let Some(url) = urls.get(target)
        {
            row["url"] = url.clone();
        }
    }
    let mut health_selectors = public_selectors;
    for row in &endpoints {
        if let Some(value) = row["url"].as_str() {
            put_selector(
                &mut health_selectors,
                format!("endpoint.{}.url", row["id"].as_str()?),
                value.into(),
            )?;
        }
    }
    let health = if let Some(check) = manifest.get("healthcheck") {
        if manifest.get("healthchecks").is_some() {
            return None;
        }
        Some(check)
    } else if let Some(checks) = manifest.get("healthchecks") {
        let checks = array(checks)?;
        if checks.is_empty() {
            return None;
        }
        for check in checks {
            if check.get("required").is_some_and(|v| !v.is_boolean())
                || !matches!(
                    check["type"].as_str(),
                    Some("process" | "http" | "tcp" | "udp" | "file" | "variable")
                )
            {
                return None;
            }
        }
        if manifest["role"] == "provider" {
            checks
                .iter()
                .find(|c| c["required"] != false && c["type"] != "process")
        } else {
            checks
                .iter()
                .find(|c| c["required"] != false)
                .or(checks.first())
        }
    } else {
        None
    };
    if let Some(check) = health
        && check["type"] == "http"
    {
        if endpoints.len() >= MAX_ENDPOINTS {
            return None;
        }
        endpoints.push(json!({"id":"health","label":"health","kind":"health","source":"healthcheck","url":url(&render(check["url"].as_str()?,id,&health_selectors)?)?}));
    }
    Some(json!({"serviceId":id,"ports":ports,"portmapping":mapping,"endpoints":endpoints}))
}

pub struct Session {
    native: Option<lasso_state::NativeInstance>,
    id: String,
    api: String,
    started: String,
}
impl Session {
    pub fn new(api: String) -> Result<Self> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("session identity unavailable"))?;
        Ok(Self {
            native: None,
            id: format!("native-owner-{:032x}", u128::from_be_bytes(bytes)),
            api,
            started: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        })
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn native(&self) -> Option<&lasso_state::NativeInstance> {
        self.native.as_ref()
    }
    pub fn supervised_id(&mut self, record: &lasso_state::NativeInstance) -> Result<()> {
        anyhow::ensure!(
            self.native.is_none() && record.api == self.api,
            "supervised session mismatch"
        );
        self.id = record.instance_id.clone();
        Ok(())
    }
    pub fn bind(&mut self, record: lasso_state::NativeInstance) -> Result<()> {
        anyhow::ensure!(
            record.instance_id == self.id && record.api == self.api,
            "native session mismatch"
        );
        self.native = Some(record);
        Ok(())
    }
    fn view(&self, revision: u64) -> V {
        let instance = json!({"instanceId":self.id,"generationId":self.id,"pid":std::process::id(),"apiUrl":self.api,"advertisedUrls":[self.api],"phase":"running","status":"active","version":env!("SERVICE_LASSO_BUILD_VERSION"),"startedAt":self.started,"updatedAt":Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"servicesRoot":null,"workspaceRoot":null,"runtimeRoot":null,"leaseExpiresAt":null,"leaseTtlMs":null});
        json!({"nativeBinding":self.native,"instance":instance,"registry":{"path":null,"activeCount":1,"staleCount":0,"unknownCount":0,"instances":[instance],"scope":"current-supervisor"},"generations":{"path":null,"activeGenerationId":self.id,"generations":[{"generationId":self.id,"instanceId":self.id,"phase":"running","startedAt":self.started}]},"selection":{"classification":"selected","reason":"native_current_supervisor_verified","selectedGenerationId":self.id,"selectedInstanceId":self.id,"candidateGenerationIds":[self.id],"endpoint":self.api,"runtimeIdentity":null,"workspaceRoot":null,"servicesRoot":null},"provenance":{"scope":"current-supervisor","workspaceRevision":revision,"unavailable":["global-instance-registry","reference-generation-registry","expiring-lease-metadata"]}})
    }
}
const LIMIT: usize = 32768;
fn network_collection(items: &BTreeMap<String, V>) -> Result<(Option<V>, &'static str)> {
    let mut rows = vec![];
    let mut bytes = 16;
    for (id, manifest) in items {
        let Some(row) = network(id, manifest) else {
            return Ok((None, "unsupported_network_source"));
        };
        bytes += serde_json::to_vec(&row)?.len() + 1;
        if bytes > LIMIT {
            return Ok((None, "projection_too_large"));
        }
        rows.push(row);
    }
    rows.sort_by(|a, b| {
        lasso_engine_prototype::locale(
            a["serviceId"].as_str().unwrap(),
            b["serviceId"].as_str().unwrap(),
        )
    });
    Ok((Some(json!({"services":rows})), "available"))
}
pub fn project(rt: &mut Runtime, kind: &str, session: &Session) -> Result<V> {
    // A current-owner view requires revalidation of the held native root/lease.
    rt.operations()?;
    let (value, reason) = match kind {
        "runtime-instance" => (Some(session.view(rt.revision())), "available"),
        "network" => network_collection(&rt.inventory.services)?,
        "lifetime-metrics" if rt.metrics_pristine() => (None, "producer_uninitialized"),
        "lifetime-metrics" => {
            if rt
                .inventory
                .services
                .keys()
                .any(|id| service_id(id).is_none())
            {
                (None, "source_unavailable")
            } else {
                match rt.metrics_collection() {
                    Ok(value) => (Some(value), "available"),
                    Err(_) => (None, "source_unavailable"),
                }
            }
        }
        // A read never initializes or repairs the owned ledger.
        "operator-inbox" => match rt.inbox_counts() {
            Ok(counts) => (Some(counts), "available"),
            Err(_) => (None, "source_unavailable"),
        },
        _ => (None, "source_unavailable"),
    };
    if serde_json::to_vec(&value)?.len() > LIMIT {
        return Ok(
            json!({"observability":{"kind":kind,"available":false,"reason":"projection_too_large"}}),
        );
    }
    Ok(
        json!({"observability":{"kind":kind,"available":value.is_some(),"reason":reason,"value":value}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoint_projection_preserves_declared_order_and_public_port_aliases() {
        let input = json!({"endpoints":[{"id":"web","kind":"network","protocol":"http","port":{"default":8080}}, {"id":"alias","kind":"url","target":"web","url":"http://${endpoint.web.bind}:${endpoint.web.port}/"}],"ports":{"db":5432},"portmapping":{"Database":"${DB_PORT}","Extra TCP":"9000"},"urls":[{"label":"web","url":"https://example.test/"}],"healthcheck":{"type":"http","url":"http://127.0.0.1:${DB_PORT}/health"}});
        let value = network("demo", &input).unwrap();
        let rows = value["endpoints"].as_array().unwrap();
        assert_eq!(
            rows.iter()
                .map(|row| row["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["web", "alias", "db", "extra_tcp", "web_url", "health"]
        );
        assert_eq!(rows[0]["url"], "http://127.0.0.1:8080/");
        assert_eq!(rows[1]["url"], rows[0]["url"]);
        assert_eq!(value["portmapping"]["Database"], "5432");
        assert_eq!(rows[5]["url"], "http://127.0.0.1:5432/health");
        assert_eq!(
            network("empty", &json!({})).unwrap(),
            json!({"serviceId":"empty","ports":{},"portmapping":{},"endpoints":[]})
        );
    }
    #[test]
    fn unsupported_private_network_sources_are_unavailable_before_ipc() {
        for raw in [
            "https://user:fixture-private@example.test/",
            "https://example.test/?access_token=fixture-private",
            "${ENV_TOKEN}",
            "file:///private/root",
        ] {
            assert!(network("demo", &json!({"urls":[{"label":"endpoint","url":raw}]})).is_none());
        }
        assert!(network("demo", &json!({"ports":{"PASSWORD":1234}})).is_none());
        assert!(
            network(
                "demo",
                &json!({"endpoints":[{"id":"socket","kind":"socket","path":"/private"}]})
            )
            .is_none()
        );
    }
    #[test]
    fn render_bounds_and_explicit_types_precede_expansion() {
        let values = BTreeMap::new();
        assert!(render(&"x".repeat(MAX_TEXT + 1), "demo", &values).is_none());
        assert!(render(&"${SERVICE_ID}".repeat(200), &"x".repeat(256), &values).is_none());
        assert_eq!(
            render(&"x".repeat(MAX_TEXT), "demo", &values)
                .unwrap()
                .len(),
            MAX_TEXT
        );
        let too_many = (0..=MAX_SELECTORS)
            .map(|index| (format!("endpoint.{index}.port"), "8080".into()))
            .collect();
        assert!(render("http://127.0.0.1/", "demo", &too_many).is_none());
        let malformed =
            json!({"endpoints":[{"id":"web","kind":"network","bind":42,"port":{"default":8080}}]});
        assert!(selectors(&malformed, &Map::new()).is_none());
        assert!(network("demo", &malformed).is_none());
        let malformed =
            json!({"endpoints":[{"id":"web","kind":"network","label":42,"port":{"default":8080}}]});
        assert!(network("demo", &malformed).is_none());
        assert!(
            selectors(
                &json!({"endpoints":vec![json!({});MAX_ENDPOINTS+1]}),
                &Map::new()
            )
            .is_none()
        );
    }
    #[test]
    fn selected_healthcheck_matches_reference_provider_normalization() {
        let mut manifest = json!({"role":"provider","endpoints":[{"id":"web","kind":"network","protocol":"http","port":{"default":8080}}],"urls":[{"label":"Ready","url":"http://${endpoint.web.bind}:${endpoint.web.port}/health"}],"healthchecks":[{"id":"process","type":"process"},{"id":"http","type":"http","url":"${endpoint.ready.url}"}]});
        let provider = network("demo", &manifest).unwrap();
        assert_eq!(
            provider["endpoints"].as_array().unwrap().last().unwrap()["source"],
            "healthcheck"
        );
        assert_eq!(
            provider["endpoints"].as_array().unwrap().last().unwrap()["url"],
            "http://127.0.0.1:8080/health"
        );
        manifest["role"] = json!("service");
        let service = network("demo", &manifest).unwrap();
        assert_ne!(
            service["endpoints"].as_array().unwrap().last().unwrap()["source"],
            "healthcheck"
        );
    }
    #[test]
    fn closed_fields_reject_private_paths_and_unknown_transport_metadata() {
        for field in [
            "id",
            "label",
            "bind",
            "target",
            "protocol",
            "transport",
            "exposure",
        ] {
            let mut entry = json!({"id":"endpoint","kind":"network","port":{"default":8080}});
            entry[field] = json!("/tmp/native-private-path-canary");
            assert!(
                network("demo", &json!({"endpoints":[entry]})).is_none(),
                "{field}"
            );
        }
        for (field, value) in [
            ("bind", "arbitrary-host"),
            ("protocol", "ssh"),
            ("transport", "shell"),
            ("exposure", "arbitrary"),
        ] {
            let mut entry = json!({"id":"endpoint","kind":"network","port":{"default":8080}});
            entry[field] = json!(value);
            assert!(network("demo", &json!({"endpoints":[entry]})).is_none());
        }
        assert!(network("demo", &json!({"ports":{"/tmp/private-port-canary":8080}})).is_none());
        for marker in [
            "token=canary",
            "secret:canary",
            "credential:canary",
            "session_cookie=canary",
        ] {
            assert!(network("demo",&json!({"endpoints":[{"id":"endpoint","label":marker,"kind":"network","port":{"default":8080}}]})).is_none());
            assert!(network("demo", &json!({"portmapping":{(marker):8080}})).is_none());
        }
        assert!(service_id("demo").is_some());
        assert!(service_id("secret=canary").is_none());
        assert!(service_id("@secretsbroker/secret").is_none());
        assert!(network("@secretsbroker", &json!({})).is_some());
        assert!(network("@secretsbroker",&json!({"endpoints":[{"id":"endpoint","label":"credential:canary","kind":"network","port":{"default":8080}}]})).is_none());
    }
    #[test]
    fn oversized_network_is_a_classified_unavailable_source() {
        let endpoints:Vec<_>=(0..218).map(|index|json!({"id":format!("endpoint_{index}"),"label":format!("Endpoint {index}"),"kind":"network","protocol":"tcp","port":{"default":10000+index}})).collect();
        let items = BTreeMap::from([("demo".into(), json!({"endpoints":endpoints}))]);
        let (value, reason) = network_collection(&items).unwrap();
        assert!(value.is_none());
        assert_eq!(reason, "projection_too_large");
    }
    #[test]
    fn instance_scope_is_current_owner_and_never_a_global_registry_claim() {
        let session = Session::new("http://127.0.0.1:12345".into()).unwrap();
        let value = session.view(7);
        assert_eq!(value["instance"]["pid"], std::process::id());
        assert_eq!(value["selection"]["endpoint"], "http://127.0.0.1:12345");
        assert_eq!(value["registry"]["scope"], "current-supervisor");
        assert!(value["instance"]["workspaceRoot"].is_null());
        assert!(value["instance"]["leaseExpiresAt"].is_null());
        assert!(
            value["provenance"]["unavailable"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "global-instance-registry")
        );
    }
}
