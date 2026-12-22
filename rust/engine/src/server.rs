//! Authenticated loopback projections of a single immutable sanitized snapshot.
use crate::{Request, id, name, string};
use serde_json::{Value as V, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::{Duration, Instant},
};
const PREFIX: &str = "/api/operator/v2";
fn availability() -> V {
    json!({"supported":true,"available":true,"reasonCode":null})
}
fn envelope(data: V) -> V {
    json!({"contractVersion":"service-lasso-operator.v2","requestId":"prototype-read","generatedAt":chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),"data":data})
}
fn page(rows: Vec<V>, query: &str, default: usize) -> (u16, V) {
    let params: Vec<_> = query.split('&').filter_map(|p| p.split_once('=')).collect();
    let limit = params
        .iter()
        .find(|(k, _)| *k == "limit")
        .map(|(_, v)| v.parse::<usize>())
        .unwrap_or(Ok(default));
    let offset = params
        .iter()
        .find(|(k, _)| *k == "cursor")
        .map(|(_, v)| v.strip_prefix("p-").and_then(|s| s.parse::<usize>().ok()));
    let Ok(limit) = limit else {
        return (400, json!({"error":"invalid_limit"}));
    };
    let start = match offset {
        None => 0,
        Some(Some(n)) if n < rows.len() => n,
        _ => return (400, json!({"error":"invalid_cursor"})),
    };
    if !(1..=100).contains(&limit) {
        return (400, json!({"error":"invalid_limit"}));
    }
    let end = (start + limit).min(rows.len());
    (
        200,
        envelope(
            json!({"snapshotId":"prototype-snapshot","sourceRevision":"prototype-immutable","expiresAt":"2099-01-01T00:00:00.000Z","nextCursor":if end<rows.len(){Some(format!("p-{end}"))}else{None},"truncated":false,"rows":rows[start..end]}),
        ),
    )
}
fn service(s: &V) -> V {
    json!({"serviceId":id(s),"displayName":name(s),"description":s["description"].as_str().unwrap_or(""),"definitionRevision":"snapshot","generation":"snapshot","modelEpoch":"snapshot","installed":"unknown","configured":"unknown","running":"unknown","healthStatus":"unknown","updateStatus":"unknown","inboxUnread":null,"queuePending":null,"capabilityIds":["read_overview","read_graph"]})
}
fn discovery() -> V {
    envelope(
        json!({"metadataRevision":"snapshot","modelEpoch":"snapshot","supportedJourneys":["overview","graph"],"mutationSemantics":"unavailable","limits":{"requestBytes":65536,"responseBytes":262144,"errorBytes":8192,"depth":16,"totalValues":8192,"propertyNameBytes":128,"publicStringBytes":4096,"idBytes":128,"summaryBytes":512,"displayNameBytes":256,"descriptionBytes":1024,"pageRows":100,"contextBytes":4096},"capabilities":(["read_overview","read_graph"].map(|c|json!({"id":c,"availability":availability(),"requiredProfile":"observer","requiredScopes":["service-lasso:read"],"confirmationPolicy":"none","bindingRequirements":[]})))}),
    )
}
fn tui_id(s: &str) -> bool {
    let s = s.strip_prefix('@').unwrap_or(s);
    let base = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    !s.is_empty()
        && s.len() <= 128
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && !s.ends_with('.')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        && !matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && matches!(base.as_bytes()[3], b'1'..=b'9'))
}
fn graph(r: &Request) -> Result<Vec<V>, String> {
    let edges = r.edges()?;
    let mut ids: Vec<_> = r.services.iter().map(|s| id(s).to_owned()).collect();
    for edge in &edges {
        let dep = string(&edge["from"]);
        if !ids.iter().any(|x| x == dep) {
            ids.push(dep.into())
        }
    }
    let mut rows = Vec::new();
    for sid in ids {
        let mut incoming:Vec<_>=edges.iter().filter(|e|e["to"]==sid).map(|e|json!({"fromServiceId":e["from"],"toServiceId":sid,"kind":"service","state":if r.get(string(&e["from"])).is_ok(){"satisfied"}else{"blocked"}})).collect();
        incoming.sort_by(|a, b| string(&a["fromServiceId"]).cmp(string(&b["fromServiceId"])));
        let exists = r.get(&sid).is_ok();
        let node = json!({"serviceId":sid,"role":if exists{"service"}else{"unknown"},"presence":if exists{"present"}else{"missing"},"availability":if exists{availability()}else{json!({"supported":true,"available":false,"reasonCode":"dependency_blocked"})}});
        let total = incoming.len();
        if total == 0 {
            rows.push(json!({"node":node,"edges":[],"edgeOffset":0,"edgeTotal":0,"complete":true}))
        } else {
            for (i, part) in incoming.chunks(16).enumerate() {
                rows.push(json!({"node":node,"edges":part,"edgeOffset":i*16,"edgeTotal":total,"complete":i*16+part.len()==total}))
            }
        }
    }
    Ok(rows)
}
pub fn route(r: &Request, method: &str, target: &str, authenticated: bool) -> (u16, V) {
    if !authenticated {
        return (401, json!({"error":"authentication_required"}));
    }
    if method != "GET" {
        return (405, json!({"error":"read_only_prototype"}));
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let Some(path) = path.strip_prefix(PREFIX) else {
        return (404, json!({"error":"unsupported_route"}));
    };
    match path {
        "/discovery" => (200, discovery()),
        "/reconciliation-context" => {
            let binding = format!("slrc_{}", "1".repeat(64));
            (
                200,
                json!({"contractVersion":"service-lasso-durable-reconciliation-context.v1","context":{"instanceBinding":binding,"workspaceBinding":binding,"actorBinding":binding,"clientBinding":binding}}),
            )
        }
        "/services" => page(r.services.iter().map(service).collect(), query, 25),
        "/graph" => match graph(r) {
            Ok(rows) => page(rows, query, 10),
            Err(_) => (409, json!({"error":"dependency_blocked"})),
        },
        "/stack-runtime" => {
            let decoded = query
                .replace("%40", "@")
                .replace("%2D", "-")
                .replace("%2E", ".")
                .replace("%5F", "_");
            let ids: Vec<_> = decoded
                .split('&')
                .filter_map(|x| x.strip_prefix("serviceId="))
                .collect();
            if ids.len() > 25
                || ids.iter().any(|x| r.get(x).is_err())
                || ids.iter().enumerate().any(|(i, x)| ids[..i].contains(x))
            {
                return (400, json!({"error":"invalid_service_ids"}));
            }
            (
                200,
                envelope(
                    json!({"observedAt":chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),"coreUptimeMs":null,"activeOperations":null,"incidents":null,"rows":ids.iter().map(|sid|json!({"serviceId":sid,"stackIntent":if r.get(sid).unwrap()["enabled"]==false{Some("disabled")}else{None},"uptimeMs":null,"restartCount":null})).collect::<Vec<_>>()}),
                ),
            )
        }
        _ => (404, json!({"error":"unsupported_route"})),
    }
}
pub fn serve(r: Request) -> Result<(), Box<dyn std::error::Error>> {
    serve_inner(r, None)
}
pub fn serve_supervised(r: Request, generation: u64) -> Result<(), Box<dyn std::error::Error>> {
    if generation == 0 {
        return Err("Invalid generation".into());
    }
    serve_inner(r, Some(generation))
}
fn serve_inner(r: Request, generation: Option<u64>) -> Result<(), Box<dyn std::error::Error>> {
    // The TUI wire contract rejects nonportable IDs; planning still accepts Unicode.
    if r.services.iter().any(|s| {
        !tui_id(id(s))
            || name(s).chars().any(char::is_control)
            || s["description"]
                .as_str()
                .is_some_and(|d| d.len() > 1024 || d.chars().any(char::is_control))
    }) {
        return Err("Snapshot has unsupported operator display fields or IDs".into());
    }
    let token =
        std::env::var("LASSO_PROTOTYPE_TOKEN").map_err(|_| "LASSO_PROTOTYPE_TOKEN is required")?;
    if token.is_empty() || token.len() > 8192 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("Invalid prototype token".into());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    if generation.is_some() {
        let stopped = stopped.clone();
        std::thread::Builder::new()
            .name("parent-control".into())
            .spawn(move || {
                let mut buf = [0; 256];
                loop {
                    match std::io::stdin().read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                }
                stopped.store(true, std::sync::atomic::Ordering::Release);
            })?;
    }
    listener.set_nonblocking(generation.is_some())?;
    let api = format!("http://{}", listener.local_addr()?);
    let readiness = match generation {
        Some(generation) => {
            json!({"api":api,"mode":"supervised","generation":generation,"pid":std::process::id()})
        }
        None => json!({"api":api,"mode":"read-only-snapshot"}),
    };
    println!("{readiness}");
    std::io::stdout().flush()?;
    while !stopped.load(std::sync::atomic::Ordering::Acquire) {
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::Interrupted
                        | std::io::ErrorKind::ConnectionAborted
                        | std::io::ErrorKind::ConnectionReset
                ) =>
            {
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        if stream.set_nonblocking(false).is_err() {
            continue;
        }
        if stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .is_err()
        {
            continue;
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut bytes = Vec::new();
        let mut byte = [0];
        while bytes.len() < 16384 && !stopped.load(std::sync::atomic::Ordering::Acquire) {
            let Some(remaining) = deadline
                .checked_duration_since(Instant::now())
                .filter(|remaining| !remaining.is_zero())
            else {
                break;
            };
            if stream
                .set_read_timeout(Some(if generation.is_some() {
                    remaining.min(Duration::from_millis(50))
                } else {
                    remaining
                }))
                .is_err()
            {
                break;
            }
            match stream.read(&mut byte) {
                Ok(1) => {
                    bytes.push(byte[0]);
                    if bytes.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                Err(e)
                    if generation.is_some()
                        && matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock
                                | std::io::ErrorKind::TimedOut
                                | std::io::ErrorKind::Interrupted
                        ) =>
                {
                    continue;
                }
                _ => break,
            }
        }
        if stopped.load(std::sync::atomic::Ordering::Acquire) {
            break;
        }
        let (status, body) = if !bytes.ends_with(b"\r\n\r\n") {
            (431, json!({"error":"request_header_limit"}))
        } else if let Ok(text) = std::str::from_utf8(&bytes) {
            let mut lines = text.split("\r\n");
            let first: Vec<_> = lines.next().unwrap_or("").split_whitespace().collect();
            let tokens: Vec<_> = lines
                .filter_map(|l| l.split_once(':'))
                .filter(|(k, _)| k.eq_ignore_ascii_case("x-service-lasso-admin-token"))
                .collect();
            let auth = tokens.len() == 1 && tokens[0].1.trim() == token;
            if first.len() != 3 || first[2] != "HTTP/1.1" {
                (400, json!({"error":"invalid_request"}))
            } else {
                if let Some(generation) = generation.filter(|_| first[1] == "/__lasso/health") {
                    if !auth {
                        (401, json!({"error":"authentication_required"}))
                    } else if first[0] != "GET" {
                        (405, json!({"error":"read_only_prototype"}))
                    } else {
                        (
                            200,
                            json!({"generation":generation,"pid":std::process::id(),"ready":true}),
                        )
                    }
                } else {
                    route(&r, first[0], first[1], auth)
                }
            }
        } else {
            (400, json!({"error":"invalid_request"}))
        };
        let mut body = body.to_string();
        let mut status = status;
        if body.len() > 262144 {
            body = json!({"error":"response_limit"}).to_string();
            status = 413
        }
        let _ = write!(
            stream,
            "HTTP/1.1 {status} Prototype\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn denies_all_mutations_and_protected_reads() {
        let r:Request=serde_json::from_value(json!({"schemaVersion":"service-lasso-rust-snapshot.v1","services":[],"platform":"linux","arch":"x64"})).unwrap();
        for method in ["POST", "PUT", "PATCH", "DELETE"] {
            assert_eq!(route(&r, method, "/api/operator/v2/services", true).0, 405)
        }
        assert_eq!(route(&r, "GET", "/api/operator/v2/services", false).0, 401);
        assert_eq!(route(&r, "GET", "/api/operator/v2/unknown", true).0, 404);
        assert_eq!(
            route(&r, "GET", "/api/operator/v2/services?cursor=p-9", true).0,
            400
        );
        assert_eq!(
            route(&r, "GET", "/api/operator/v2/services", true).1["data"]["rows"],
            json!([])
        );
    }
}
