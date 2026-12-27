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
    let mut candidates = 0usize;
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
        if let Some((start, end)) = bounds(e, n as u16)? {
            candidates += usize::from(end - start) + 1;
            ensure!(candidates <= 256, "endpoint range budget exceeded");
        }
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

fn bounds(endpoint: &Value, preferred: u16) -> Result<Option<(u16, u16)>> {
    let Some(range) = endpoint["port"].get("range") else {
        return Ok(None);
    };
    let number = |key: &str| {
        range[key]
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .filter(|n| *n > 0)
            .context("invalid endpoint range")
    };
    let (start, end) = (number("start")?, number("end")?);
    ensure!(
        range.as_object().is_some_and(|r| r.len() == 2) && (start..=end).contains(&preferred),
        "invalid preferred port range"
    );
    Ok(Some((start, end)))
}

/// Network endpoint ports precede explicit legacy ports in Config. Reproject
/// only a validated range, never a fixed endpoint or the original inventory.
pub(crate) fn project(manifest: &mut Value, ports: &[SocketAddr]) -> Result<()> {
    if let Some(entries) = manifest.get_mut("endpoints").and_then(Value::as_array_mut) {
        for (i, e) in entries
            .iter_mut()
            .filter(|e| e["kind"] == "network")
            .enumerate()
        {
            if e["port"].get("range").is_none() {
                continue;
            }
            let selected = ports.get(i).context("missing reserved port")?.port();
            bounds(e, selected)?;
            e["port"]["default"] = selected.into();
        }
    }
    Ok(())
}

pub(crate) fn reserve(
    manifest: &Value,
    ports: &[SocketAddr],
) -> Result<Vec<std::net::TcpListener>> {
    use std::{io::ErrorKind, net::TcpListener};
    let mut held: Vec<Option<TcpListener>> = (0..ports.len()).map(|_| None).collect();
    let mut ranged = Vec::new();
    if let Some(entries) = manifest["endpoints"].as_array() {
        for (i, e) in entries
            .iter()
            .filter(|e| e["kind"] == "network")
            .enumerate()
        {
            let port = ports.get(i).context("missing endpoint port")?.port();
            if let Some((start, end)) = bounds(e, port)? {
                ranged.push((i, start, end))
            }
        }
    }
    for (i, addr) in ports.iter().enumerate() {
        if !ranged.iter().any(|(index, _, _)| *index == i) {
            held[i] = Some(TcpListener::bind(addr)?);
        }
    }
    for (i, start, end) in ranged {
        let preferred = ports[i].port();
        for port in (preferred..=end).chain(start..preferred) {
            let candidate = SocketAddr::new(ports[i].ip(), port);
            match TcpListener::bind(candidate) {
                Ok(listener) => {
                    held[i] = Some(listener);
                    break;
                }
                Err(e) if e.kind() == ErrorKind::AddrInUse => continue,
                Err(e) => return Err(e.into()),
            }
        }
        ensure!(held[i].is_some(), "endpoint allocation exhausted");
    }
    held.into_iter()
        .map(|s| s.context("incomplete endpoint reservation"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::net::TcpListener;

    fn manifest(default: u16, start: u16, end: u16) -> Value {
        json!({"endpoints":[{"id":"web","label":"Web","kind":"network","direction":"inbound",
            "bind":"127.0.0.1","exposure":"local","transport":"tcp","protocol":"http",
            "port":{"strategy":"preferred","default":default,"range":{"start":start,"end":end}}},
            {"id":"home","label":"Home","kind":"url","exposure":"local","target":"web",
             "url":"http://${endpoint.web.bind}:${endpoint.web.port}/app"}]})
    }
    #[test]
    fn port_projection_revalidates_range_and_url() {
        let mut m = manifest(9000, 8999, 9002);
        let addr = SocketAddr::from(([127, 0, 0, 1], 9001));
        project(&mut m, &[addr]).unwrap();
        let a = allocate(&m).unwrap();
        assert_eq!(a.ports, [addr]);
        assert_eq!(
            a.variables["endpoint.home.url"],
            "http://127.0.0.1:9001/app"
        );
        assert!(project(&mut m, &[]).is_err());
        assert!(project(&mut m, &[SocketAddr::from(([127, 0, 0, 1], 9003))]).is_err());
        for bad in [
            json!({"start":0,"end":9001}),
            json!({"start":9002,"end":9001}),
            json!({"start":9000,"end":9256}),
            json!({"start":8999,"end":9000}),
            json!({"start":9000,"end":9002,"other":1}),
            json!(null),
            json!({"start":1,"end":65536}),
        ] {
            m["endpoints"][0]["port"]["range"] = bad;
            assert!(allocate(&m).is_err());
        }
    }
    #[test]
    fn exhaustion_drops_earlier_fixed_listener() {
        let bind = || TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let occupied = bind();
        let n = occupied.local_addr().unwrap().port();
        let m = manifest(n, n, n);
        let fixed = bind().local_addr().unwrap();
        let ports = [occupied.local_addr().unwrap(), fixed];
        assert!(reserve(&m, &ports).is_err());
        let _released = TcpListener::bind(fixed).unwrap();
    }
}
