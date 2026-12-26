#[path = "../browser.rs"]
mod browser;
#[path = "../declarations.rs"]
mod declarations;
#[path = "../ingress.rs"]
mod ingress;
#[path = "../management.rs"]
mod management;
#[path = "../observability_source.rs"]
mod observability_source;
#[path = "../operations.rs"]
mod operations;
#[path = "../resource_samples.rs"]
mod resource_samples;
#[path = "../routes.rs"]
mod routes;
#[path = "../stdio.rs"]
mod stdio;
// Stable local listener and workspace owner. Policy children receive only sanitized requests.
#[path = "../updates.rs"]
mod updates;
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use lasso_api::wire::{self, read_frame};
use lasso_api::{Decision, Query, Role};
use lasso_native::runtime::{Request, Runtime};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    io::{BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use tokio::sync::oneshot;

struct Engine {
    child: Child,
    tx: mpsc::SyncSender<Vec<u8>>,
    rx: mpsc::Receiver<Vec<u8>>,
    epoch: u64,
    extended: bool,
}
impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Engine {
    fn new(path: &Path, epoch: u64) -> Result<Self> {
        let mut child = Command::new(path)
            .arg(epoch.to_string())
            .env_clear()
            .env(wire::NEGOTIATE, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (send, rx) = mpsc::sync_channel(1);
        let (tx, receive) = mpsc::sync_channel::<Vec<u8>>(1);
        let (select_limit, negotiated) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let Ok(hello) = read_frame(&mut output, 4096) else {
                return;
            };
            if send.send(hello).is_err() {
                return;
            }
            let Ok(limit) = negotiated.recv() else { return };
            while let Ok(frame) = read_frame(&mut output, limit) {
                if send.send(frame).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            while let Ok(bytes) = receive.recv() {
                if input.write_all(&bytes).and_then(|_| input.flush()).is_err() {
                    break;
                }
            }
        });
        let mut engine = Self {
            extended: false,
            child,
            tx,
            rx,
            epoch,
        };
        let ready: V = serde_json::from_slice(&engine.rx.recv_timeout(Duration::from_secs(4))?)?;
        engine.extended = ready
            == json!({"protocol":1,"epoch":epoch,"pid":engine.child.id(),"maxFrame":wire::MAX,"auditReader":true});
        ensure!(
            engine.extended || ready == json!({"protocol":1,"epoch":epoch,"pid":engine.child.id()}),
            "unexpected worker identity"
        );
        select_limit
            .send(engine.limit())
            .map_err(|_| anyhow::anyhow!("policy reader closed"))?;
        Ok(engine)
    }
    fn limit(&self) -> usize {
        if self.extended {
            wire::MAX
        } else {
            lasso_process::MAX_FRAME
        }
    }
    fn decide(&mut self, q: &Query) -> Result<Decision> {
        self.exchange(q, serde_json::to_vec(q)?)
    }
    fn exchange(&mut self, q: &Query, mut frame: Vec<u8>) -> Result<Decision> {
        ensure!(frame.len() < self.limit(), "policy frame exceeds limit");
        frame.push(b'\n');
        self.tx
            .try_send(frame)
            .map_err(|_| anyhow::anyhow!("worker channel closed"))?;
        let d: Decision = serde_json::from_slice(&self.rx.recv_timeout(Duration::from_secs(3))?)?;
        ensure!(
            self.epoch == d.epoch && q.revision == d.revision && d.request_id == q.request_id,
            "stale decision"
        );
        ensure!(
            d.effect.is_none() || (d.status == 200 && d.effect == q.effect()),
            "unauthorized effect"
        );
        ensure!(self.child.try_wait()?.is_none(), "revoked worker");
        Ok(d)
    }
}
fn hash(value: &[u8]) -> [u8; 32] {
    Sha256::digest(value).into()
}
fn credential(name: &str) -> Result<[u8; 32]> {
    let text = std::env::var(name)?;
    ensure!(
        (32..=512).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic()),
        "private synthetic credential required"
    );
    Ok(hash(text.as_bytes()))
}
struct Call {
    stdio: bool,
    method: String,
    target: String,
    body: V,
    role: Role,
    key: Option<String>,
    actor: [u8; 32],
    reply: oneshot::Sender<(u16, V)>,
}
struct OwnerIdentity {
    operations: operations::Operations,
    scheduled: lasso_api::scheduled::Scheduled,
    binding: String,
    session: observability_source::Session,
}
#[derive(Clone)]
struct App {
    ingress: Option<std::sync::Arc<ingress::Viewer>>,
    broker: Option<std::sync::Arc<management::Broker>>,
    sender: mpsc::SyncSender<Call>,
    admin: [u8; 32],
    observer: [u8; 32],
    host: String,
    mcp: Option<[u8; 32]>,
    audit: Option<[u8; 32]>,
    logs: Option<[u8; 32]>,
    lifecycle: Option<[u8; 32]>,
    configuration: Option<[u8; 32]>,
    sessions: std::sync::Arc<browser::Sessions>,
    updates_token: Option<[u8; 32]>,
    runtime_admin: Option<[u8; 32]>,
}
fn error(code: u16, message: &str) -> Response {
    (
        StatusCode::from_u16(code).unwrap(),
        Json(json!({"error":message})),
    )
        .into_response()
}
async fn handler(
    State(app): State<App>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    if headers.get("host").map(|v| v.as_bytes()) != Some(app.host.as_bytes())
        || headers.get_all("origin").iter().count() > 1
        || headers
            .get("origin")
            .is_some_and(|v| v.as_bytes() != format!("http://{}", app.host).as_bytes())
        || uri.authority().is_some()
    {
        return error(403, "invalid_origin");
    }
    if uri.to_string().len() > 4096 || bytes.len() > 65536 {
        return error(413, "request_limit");
    }
    let mut tokens = headers.get_all("x-service-lasso-admin-token").iter();
    let mut bearer = headers.get_all("authorization").iter();
    let standard = bearer.next();
    let local = tokens.next();
    if bearer.next().is_some() || (standard.is_some() && local.is_some()) {
        return error(401, "ambiguous_identity");
    }
    let viewer = if ingress::claimed(&headers) {
        if standard.is_some()
            || local.is_some()
            || method != Method::GET
            || uri.path() != "/api/services"
            || uri.query().is_some()
            || !bytes.is_empty()
        {
            return error(401, "invalid_ingress");
        }
        let Some(actor) = app
            .ingress
            .as_ref()
            .and_then(|i| i.verify(&headers, &app.host))
        else {
            return error(401, "invalid_ingress");
        };
        Some(actor)
    } else {
        None
    };
    let token = hash(if let Some(raw) = standard {
        raw.as_bytes().strip_prefix(b"Bearer ").unwrap_or_default()
    } else {
        local.map_or(&[][..], |h| h.as_bytes())
    });
    if tokens.next().is_some() {
        return error(401, "ambiguous_identity");
    }
    if uri.path() == "/api/runtime/auth/local" && method == Method::POST {
        if standard.is_some() || local.is_some() {
            return error(401, "ambiguous_identity");
        }
        if headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            != Some("application/json")
        {
            return error(415, "expected_json");
        }
        let Ok(body) = lasso_state::decode_bounded_json(&bytes) else {
            return error(400, "invalid_request");
        };
        if body["method"] != "token"
            || body["token"]
                .as_str()
                .is_none_or(|s| s.is_empty() || s.len() > 512)
        {
            return error(400, "invalid_request");
        }
        let provided = hash(body["token"].as_str().unwrap().as_bytes());
        let role = if bool::from(app.admin.ct_eq(&provided)) {
            Role::Admin
        } else if bool::from(app.observer.ct_eq(&provided)) {
            Role::Observer
        } else {
            return error(401, "local_auth_rejected");
        };
        let Some(token) = app.sessions.issue(role) else {
            return error(503, "session_limit");
        };
        let mut response = Json(json!({"auth":{"actor":{"authenticated":true,"kind":"local-token","actorId":if role == Role::Admin {"local-admin-token"} else {"local-observer-token"}},"mode":"local-token","blockers":[]},"session":{"kind":"local-token","token":token}})).into_response();
        response
            .headers_mut()
            .insert("cache-control", "no-store".parse().unwrap());
        return response;
    }
    let session_role = app.sessions.role(&token);
    if uri.path() == "/api/runtime/auth/logout" && method == Method::POST {
        if session_role.is_none() {
            return error(401, "authentication_required");
        }
        app.sessions.revoke(&token);
        return Json(json!({"ok":true})).into_response();
    }
    let role = if viewer.is_some() {
        Role::Observer
    } else if uri.path() == "/api/mcp" {
        if standard.is_none() {
            return error(401, "authentication_required");
        }
        if app
            .audit
            .is_some_and(|expected| bool::from(expected.ct_eq(&token)))
        {
            Role::AuditReader
        } else if app
            .logs
            .is_some_and(|expected| bool::from(expected.ct_eq(&token)))
        {
            Role::LogReader
        } else if app
            .lifecycle
            .is_some_and(|expected| bool::from(expected.ct_eq(&token)))
        {
            Role::Lifecycle
        } else if app
            .updates_token
            .is_some_and(|expected| bool::from(expected.ct_eq(&token)))
        {
            Role::Updates
        } else if app
            .runtime_admin
            .is_some_and(|expected| bool::from(expected.ct_eq(&token)))
        {
            Role::RuntimeAdmin
        } else if app
            .configuration
            .is_some_and(|expected| bool::from(expected.ct_eq(&token)))
        {
            Role::Configuration
        } else if app
            .mcp
            .is_some_and(|expected| bool::from(expected.ct_eq(&token)))
        {
            Role::McpReader
        } else {
            return error(401, "authentication_required");
        }
    } else if bool::from(app.admin.ct_eq(&token)) {
        Role::Admin
    } else if bool::from(app.observer.ct_eq(&token)) {
        Role::Observer
    } else {
        session_role.unwrap_or(Role::Anonymous)
    };
    if method == Method::GET && matches!(uri.path(), "/api/runtime/security" | "/api/security") {
        let status = lasso_api::discovery::security(role);
        let body = if uri.path() == "/api/security" {
            json!({"security":status})
        } else {
            status
        };
        let mut response = Json(body).into_response();
        response
            .headers_mut()
            .insert("cache-control", "no-store".parse().unwrap());
        return response;
    }
    if (method == Method::GET && uri.path() == "/api/runtime/auth/first-run")
        || (method == Method::POST && uri.path() == "/api/runtime/auth/first-run/acknowledge")
    {
        return error(503, "first_run_vault_not_ready");
    }
    if role == Role::Anonymous
        && !(method == Method::GET
            && matches!(uri.path(), "/api/health" | "/api/runtime/capabilities"))
    {
        return error(401, "authentication_required");
    }
    let body = if bytes.is_empty() {
        V::Null
    } else {
        if !(method == Method::POST
            || (method == Method::PUT
                && lasso_api::service_config::route(method.as_str(), &uri.to_string()).is_some())
            || (method == Method::PATCH && uri.path().ends_with("/meta")))
            || headers
                .get("content-type")
                .and_then(|s| s.to_str().ok())
                .and_then(|s| s.split(';').next())
                != Some("application/json")
        {
            return error(415, "expected_json");
        }
        match lasso_state::decode_bounded_json(&bytes) {
            Ok(v) => v,
            Err(_) => return error(400, "invalid_request"),
        }
    };
    let mut keys = headers.get_all("idempotency-key").iter();
    let key = match keys.next() {
        Some(v)
            if !v.is_empty()
                && v.len() <= 128
                && v.as_bytes().iter().all(|b| b.is_ascii_graphic())
                && keys.next().is_none() =>
        {
            Some(format!(
                "{:x}",
                Sha256::digest([&token[..], v.as_bytes()].concat())
            ))
        }
        Some(_) => return error(400, "invalid_idempotency_key"),
        None => None,
    };
    let (reply, rx) = oneshot::channel();
    if app
        .sender
        .try_send(Call {
            stdio: false,
            role,
            method: method.to_string(),
            target: uri.to_string(),
            body,
            actor: viewer.unwrap_or(token),
            key,
            reply,
        })
        .is_err()
    {
        return error(503, "busy");
    }
    match rx.await {
        Ok((200, value))
            if role == Role::Admin
                && method == Method::GET
                && lasso_api::management_read(&uri.to_string()) == Some("broker")
                && value == json!({"managementRead":"broker"}) =>
        {
            match &app.broker {
                Some(b) => b.read().await,
                None => error(503, "broker_unavailable"),
            }
        }
        Ok((status, value)) => {
            let mut response = (
                StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                Json(value),
            )
                .into_response();
            if uri.path().starts_with("/api/operator/v2/") {
                response
                    .headers_mut()
                    .insert("cache-control", "no-store".parse().unwrap());
            }
            response
        }
        Err(_) => error(503, "unavailable"),
    }
}
// Free-form manifest labels may contain paths, terminal commands or
// diagnostics. Keep an entire suspect field out of the worker and clients.
fn display(value: &V, fallback: &str) -> String {
    let text = value.as_str().unwrap_or(fallback);
    let lower = text.to_ascii_lowercase();
    if text.len() > 4096
        || text
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        || [
            "password",
            "token",
            "secret",
            "api_key",
            "api-key",
            "apikey",
            "authorization",
            "bearer ",
            "private key",
            "://",
        ]
        .iter()
        .any(|s| lower.contains(s))
    {
        return "[REDACTED]".into();
    }
    text.to_owned()
}
fn process_checks(m: &V) -> Option<Vec<V>> {
    let Some(raw) = m.get("healthchecks") else {
        return Some(vec![]);
    };
    let checks = raw.as_array()?;
    if !lasso_native::process_health_profile(checks) {
        return None;
    }
    let mut out = Vec::new();
    for entry in checks {
        if entry["type"] != "process" || entry.get("required").is_some_and(|v| !v.is_boolean()) {
            return None;
        }
        let id = match entry.get("id") {
            Some(v) => v.as_str()?,
            None => "process",
        };
        lasso_native::manifest::part(id).ok()?;
        out.push(json!({"id":id,"required":entry["required"]!=false}));
    }
    Some(out)
}

// Reuse only the current managed probe. A stopped service, ambiguous
// declaration or missing HTTP response is not a measured status.
fn managed_checks(m: &V, observation: Option<(u16, u16)>) -> Option<Vec<V>> {
    let (expected, actual) = observation?;
    if m["role"] == "provider"
        || m.get("healthcheck").is_some()
        || m.get("endpoints").is_some()
        || m.get("portmapping").is_some()
        || m["ports"].as_object()?.len() > 128
        || !lasso_native::fixed_http_profile(m)
    {
        return None;
    }
    let mut rows = Vec::new();
    let mut found = false;
    for c in m["healthchecks"].as_array()? {
        let kind = c["type"].as_str()?;
        let id = c.get("id").map_or(Some(kind), V::as_str)?;
        lasso_native::manifest::part(id).ok()?;
        match kind {
            "process" => rows.push(json!({"id":id,"required":c["required"]!=false})),
            "http"
                if !found
                    && c["required"] != false
                    && c["expected_status"].as_u64().unwrap_or(200) == u64::from(expected) =>
            {
                rows.push(json!({"id":id,"required":true,"expected":expected,"actual":actual}));
                found = true;
            }
            _ => return None,
        }
    }
    found.then_some(rows)
}

fn dependency_profile(
    m: &V,
    running: bool,
    mut probe: impl FnMut(u16) -> bool,
) -> Option<(&'static str, Option<u64>)> {
    let simple = m.get("ports").is_none_or(|p| {
        p.as_object().is_some_and(|ports| {
            ports.len() <= 128
                && ports.iter().all(|(name, port)| {
                    name.len() <= 128
                        && !name.is_empty()
                        && name
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
                        && port.as_u64().is_some_and(|n| (1..=65535).contains(&n))
                })
        })
    }) && m.get("portmapping").is_none()
        && process_checks(m).is_some()
        && m.get("endpoints").is_none()
        && m.get("healthcheck").is_none_or(|h| h["type"] == "process");

    if !simple {
        return None;
    }
    let provider = m["role"] == "provider" && m.get("healthcheck").is_none();
    let occupied = if running {
        None
    } else {
        m["ports"]
            .as_object()
            .into_iter()
            .flat_map(|o| o.values())
            .filter_map(V::as_u64)
            .find(|n| probe(*n as u16))
    };
    Some((if provider { "provider" } else { "process" }, occupied))
}

fn query(rt: &mut Runtime, epoch: u64, call: &Call, binding: &str) -> Result<Query> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("entropy"))?;
    let request_id = format!("{:032x}", u128::from_be_bytes(bytes));
    let mut services = Vec::new();
    if call.method == "GET" && call.target.split('?').next() == Some("/api/health") {
        // Health challenges depend only on the selected worker and generation.
    } else if call.role == Role::LogReader {
        let params = &call.body["params"];
        if call.target == "/api/mcp"
            && call.body["method"] == "tools/call"
            && params["name"] == lasso_api::mcp_logs::TOOL
            && let Ok(request) = lasso_api::mcp_logs::select(&params["arguments"])
            && rt.inventory.services.contains_key(request.service)
        {
            let mut row = json!({"id":request.service});
            if let Ok(snapshot) = rt.private_output(request.service)
                && let Some(window) = snapshot.output
                && window.dropped == 0
            {
                let total = window.events.len();
                let end = request.cursor.unwrap_or(total);
                let start = end.saturating_sub(request.limit);
                if end > total {
                    row["log"] = V::Null;
                } else {
                    let mut entries = Vec::new();
                    for (i, event) in window.events.iter().enumerate().take(end).skip(start) {
                        let (text, truncated) = lasso_operator_logs::redact_line(
                            &event.text,
                            &rt.inventory.root.join(request.service).to_string_lossy(),
                            rt.workspace_root().to_str(),
                        );
                        let summary = display(&V::String(text), "");
                        entries.push(json!({"source":{"kind":"current","archiveId":null,"lineNumber":i+1},"stream":event.stream,"summary":summary,"truncated":truncated}));
                    }
                    row["log"] = json!({"type":"default","totalLines":total,"cursor":end.to_string(),"nextCursor":(start>0).then(||start.to_string()),"limit":request.limit,"entries":entries});
                }
            }
            services.push(row);
        }
    } else if call.role == Role::AuditReader {
        services.extend(rt.inventory.services.keys().map(|id| json!({"id":id})));
    } else if call.role != Role::Anonymous
        || (call.method == "GET"
            && call.target.split('?').next() == Some("/api/runtime/capabilities"))
    {
        let diagnostic = matches!(call.role, Role::Admin | Role::Observer)
            && call.method == "GET"
            && call.target.split('?').next() == Some("/api/diagnostics/dependencies");
        for observed in rt.diagnostic_list()? {
            let status = &observed.lifecycle;
            let id = status["serviceId"].as_str().context("service")?;
            let m = &rt.inventory.services[id];
            let dependencies = if diagnostic
                || call.target.split('?').next().is_some_and(|path| {
                    path == "/api/dependencies" || path.starts_with("/api/dependencies/")
                }) {
                json!(
                    rt.inventory
                        .graph
                        .dependencies(id)
                        .map_err(anyhow::Error::msg)?
                )
            } else {
                m["depend_on"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into()
            };
            let profile = if diagnostic {
                dependency_profile(m, status["running"] == true, |port| {
                    std::net::TcpListener::bind(("127.0.0.1", port)).is_err()
                })
            } else {
                None
            };
            let occupied = if diagnostic {
                profile.and_then(|p| p.1)
            } else if status["running"] != true
                && (call.role == Role::McpReader
                    && ((call.body["method"] == "tools/call"
                        && call.body["params"]["name"] == "service_lasso_dependency_status")
                        || (call.body["method"] == "resources/read"
                            && call.body["params"]["uri"]
                                .as_str()
                                .is_some_and(|s| s.ends_with("/dependencies")))))
            {
                m["ports"]
                    .as_object()
                    .into_iter()
                    .flat_map(|o| o.values())
                    .filter_map(V::as_u64)
                    .filter(|v| (1..=65535).contains(v))
                    .find(|port| std::net::TcpListener::bind(("127.0.0.1", *port as u16)).is_err())
            } else {
                None
            };
            services.push(json!({"id":id,"name":display(&m["name"],id),"description":display(&m["description"],""),"enabled":m["enabled"]!=false,"dependencies":dependencies,"source":"manifest","status":"discovered","role":if m["role"]=="provider"{"provider"}else{"service"},"version":m["version"].as_str().map(|_|display(&m["version"],"")),"ports":if diagnostic && profile.is_none(){serde_json::Map::new()}else{m["ports"].as_object().cloned().unwrap_or_default()},"providerRequirements":[],"lifecycle":status}));
            let path = call.target.split('?').next().unwrap_or("");
            if call.method == "GET"
                && (path == "/api/updates"
                    || (path.starts_with("/api/services/") && path.ends_with("/updates")))
            {
                services.last_mut().unwrap()["update"] = rt
                    .release_status(id)
                    .unwrap_or_else(|| rt.update_status(id));
            }

            if call.role == Role::McpReader && call.target == "/api/mcp" {
                let params = &call.body["params"];
                let resource = params["uri"].as_str().unwrap_or("").replace("%40", "@");
                if params["name"] == "service_lasso_runtime_status"
                    || resource == "servicelasso://runtime"
                {
                    services.last_mut().unwrap()["failedLaunch"] = json!(rt.launch_failed(id));
                }
                if params["name"] == "service_lasso_update_status"
                    || resource == format!("servicelasso://services/{id}/updates")
                {
                    services.last_mut().unwrap()["update"] = rt
                        .release_status(id)
                        .unwrap_or_else(|| rt.update_status(id));
                }
                if (params["name"] == "service_lasso_recovery_status"
                    && params["arguments"]["serviceId"] == id)
                    || resource == format!("servicelasso://services/{id}/recovery")
                {
                    services.last_mut().unwrap()["recovery"] = rt.recovery_history(id);
                }
                if (matches!(
                    params["name"].as_str(),
                    Some("service_lasso_secret_metadata" | "service_lasso_diagnostics_summary")
                ) || matches!(
                    params["uri"].as_str(),
                    Some("servicelasso://secret-metadata" | "servicelasso://diagnostics")
                )) && let Some(report) = declarations::project(id, m)
                {
                    services.last_mut().unwrap()["declarations"] = report;
                }
                if params["name"] == "service_lasso_list_routes"
                    || params["uri"]
                        .as_str()
                        .is_some_and(|u| u.ends_with("/routes"))
                {
                    let row = services.last_mut().unwrap();
                    if let Some(values) = routes::project(id, row["name"].as_str().unwrap_or(id), m)
                    {
                        row["routes"] = values;
                    }
                }
                let requested = match call.body["method"].as_str() {
                    Some("tools/call") if params["name"] == "service_lasso_config_drift" => {
                        params["arguments"]["serviceId"] == id
                    }
                    Some("resources/read") => params["uri"].as_str().is_some_and(|uri| {
                        uri.replace("%40", "@") == format!("servicelasso://services/{id}/drift")
                    }),
                    _ => false,
                };
                if requested && let Ok(report) = rt.config_drift(id) {
                    services.last_mut().unwrap()["drift"] = report;
                }
            }
            if call.target.starts_with("/api/dashboard") && m.get("isolation").is_some() {
                services.last_mut().unwrap()["customIsolation"] = json!(true);
            }
            if diagnostic
                && status["running"] == true
                && status["configured"] == true
                && let Some(checks) = managed_checks(m, observed.http)
            {
                let row = services.last_mut().unwrap();
                row["diagnosticProfile"] = json!("process");
                row["processChecks"] = V::Array(checks);
                row["ports"] = m["ports"].clone();
            } else if let Some((name, _)) = profile {
                let row = services.last_mut().unwrap();
                row["diagnosticProfile"] = json!(name);
                if name == "process"
                    && let Some(checks) = process_checks(m)
                    && !checks.is_empty()
                {
                    row["processChecks"] = V::Array(checks);
                }
            }
            if let Some(port) = occupied {
                services.last_mut().unwrap()["occupiedPort"] = json!(port);
            }
        }
    }
    Ok(Query {
        epoch,
        revision: rt.revision(),
        request_id,
        role: call.role,
        method: call.method.clone(),
        target: call.target.clone(),
        body: if lasso_api::queue_http::private(&call.target, &call.body) {
            json!({"queueExecution":true})
        } else if lasso_api::service_config::route(&call.method, &call.target).is_some() {
            json!({"editorIntent":true})
        } else if matches!(
            call.role,
            Role::Lifecycle | Role::Configuration | Role::RuntimeAdmin | Role::Updates
        ) && call.body["method"] == "tools/call"
        {
            json!({"id":call.body["id"],"jsonrpc":call.body["jsonrpc"],"method":"tools/call","params":{"name":call.body["params"]["name"]}})
        } else {
            call.body.clone()
        },
        services,
        audit: if call.role == Role::AuditReader
            && call.body["method"] == "tools/call"
            && call.body["params"]["name"] == "service_lasso_audit_search"
        {
            rt.audit_projection()?
        } else {
            vec![]
        },
        digest: rt.inventory.digest.clone(),
        binding: if call.stdio {
            format!(
                "slrc_{:x}",
                Sha256::digest([binding.as_bytes(), b"stdio-v1", &call.actor].concat())
            )
        } else if matches!(
            call.role,
            Role::Lifecycle | Role::Configuration | Role::RuntimeAdmin | Role::Updates
        ) {
            format!(
                "slrc_{:x}",
                Sha256::digest(
                    [
                        binding.as_bytes(),
                        format!("{:?}", call.role).as_bytes(),
                        &call.actor
                    ]
                    .concat()
                )
            )
        } else {
            format!(
                "slrc_{:x}",
                Sha256::digest(format!("{binding}:{:?}", call.role))
            )
        },
    })
}
fn update_http(rt: &mut Runtime, q: &Query, action: &str, id: Option<String>) -> Result<(u16, V)> {
    use lasso_native::runtime::ReleaseAction;
    let target = if action == "check" {
        q.body["serviceId"].as_str().map(str::to_owned)
    } else {
        id
    };
    let mut ids = if let Some(id) = target {
        vec![id]
    } else {
        rt.inventory.services.keys().cloned().collect()
    };
    ids.sort_by(|a, b| lasso_engine_prototype::locale(a, b));
    if ids.iter().any(|id| !rt.inventory.services.contains_key(id)) {
        return Ok((404, json!({"error":"unknown_service"})));
    }
    if rt.inbox_counts().is_err() {
        return Ok((503, json!({"error":"inbox_unavailable"})));
    }
    let act = match action {
        "check" => ReleaseAction::Check,
        "download" => ReleaseAction::Download,
        _ => ReleaseAction::Install,
    };
    let mut checked = Vec::new();
    for id in ids {
        // The supervisor owns both the generation and candidate selection. No URL
        // or path from a remote body enters acquisition or replacement.
        let forced = action == "install" && q.body["force"] == true;
        let success = rt
            .apply_release_with_force(rt.revision(), &id, act, false, forced)
            .is_ok();
        rt.record_effect(&id, "update", &q.request_id, success)?;
        if !success {
            return Ok((409, json!({"error":"update_rejected"})));
        }
        let state = rt.release_status(&id).unwrap_or(V::Null);
        let Some(public) = lasso_api::update_http::row(&json!({"id":id,"update":state})) else {
            return Ok((503, json!({"error":"update_state_unavailable"})));
        };
        let update = public["update"].clone();
        let result = json!({"serviceId":id,"status":update["lastCheck"]["status"],"checkedAt":update["lastCheck"]["checkedAt"],
            "reason":update["lastCheck"]["reason"],"available":update["available"],"provenance":null});
        if action == "check" {
            checked.push(json!({"serviceId":id,"result":result,"recommendedAction":if state["available"].is_null(){"none"}else{"download"},"update":update}));
        } else if action == "download" {
            return Ok((
                200,
                json!({"action":"download","serviceId":id,"result":result,"update":update,"archivePath":null}),
            ));
        } else {
            return Ok((
                200,
                json!({"action":"install","serviceId":id,"update":update,"state":{"installed":true,"running":false},
                "forced":forced,"stoppedForInstall":false,"restartRequired":false,"restartedAfterInstall":false,
                "rollbackReadiness":rt.release_rollback_readiness(&id)}),
            ));
        }
    }
    Ok((200, json!({"action":"check","services":checked})))
}

fn execute(rt: &mut Runtime, d: Decision, key: Option<&str>) -> Result<(u16, V)> {
    let Some(e) = d.effect else {
        return Ok((d.status, d.result));
    };
    let request = Request {
        action: e.action.clone(),
        generation: Some(d.revision),
        service_id: Some(e.service_id.clone()),
        offline: false,
    };
    let result = if let Some(key) = key {
        rt.execute_once(request, key)
    } else {
        let outcome = rt.dispatch(request);
        rt.record_effect(&e.service_id, &e.action, &d.request_id, outcome.is_ok())?;
        outcome
    };
    match result {
        Ok(mut result) => {
            result["runtime"] =
                json!({"pid":result["pid"],"ports":rt.inventory.services[&e.service_id]["ports"]});
            Ok((
                200,
                json!({"ok":true,"action":e.action,"serviceId":e.service_id,"state":result}),
            ))
        }
        Err(_) => Ok((
            409,
            json!({"error":"lifecycle_rejected","requestId":d.request_id}),
        )),
    }
}
fn actor(
    mut rt: Runtime,
    mut path: PathBuf,
    mut engine: Engine,
    mut channel: Option<updates::Channel>,
    rx: mpsc::Receiver<Call>,
    stop: mpsc::Receiver<()>,
    identity: OwnerIdentity,
) -> Result<()> {
    let OwnerIdentity {
        binding,
        session,
        mut operations,
        mut scheduled,
    } = identity;
    let mut next = Instant::now();
    let schedule_binding = lasso_api::scheduled::owner_binding(&binding);
    let mut retire_at = Instant::now() + Duration::from_secs(60);
    let mut fenced = false;
    let mut interrupted_read = None;
    let mut restarts = std::collections::VecDeque::new();
    let mut epoch = engine.epoch;
    let mut retry_at = Instant::now();
    loop {
        if stop.try_recv().is_ok() {
            return rt.shutdown();
        }
        if Instant::now() >= next {
            rt.tick()?;
            if !fenced && engine.child.try_wait()?.is_none() {
                operations.dispatch_due(&mut rt, engine.epoch, |q| {
                    let name = &q.body["params"]["name"];
                    engine.extended
                        && engine.decide(q).is_ok_and(|d| {
                            d.status == 200
                                && d.effect.is_none()
                                && d.result == json!({"guardedTool":name})
                        })
                })?;
                scheduled.tick(&mut rt, &schedule_binding, |q| {
                    let mut q = q.clone();
                    q.epoch = engine.epoch;
                    engine.decide(&q)
                })?;
            }
            if Instant::now() >= retire_at {
                operations.retire(&mut rt)?;
                retire_at = Instant::now() + Duration::from_secs(60);
            }
            next = Instant::now() + Duration::from_millis(250)
        }
        if !fenced
            && let Some(channel) = channel.as_mut()
            && channel.tick(&mut engine, &mut path, &mut epoch).is_err()
        {
            fenced = true;
            let _ = engine.child.kill();
            let _ = engine.child.wait();
            if !stdio::enabled() {
                println!("{}", json!({"event":"update_recovery_required"}));
            }
        }
        if engine.child.try_wait()?.is_some() {
            while restarts
                .front()
                .is_some_and(|t: &Instant| t.elapsed() > Duration::from_secs(60))
            {
                restarts.pop_front();
            }
            if !fenced && restarts.len() < 5 && Instant::now() >= retry_at {
                if channel.as_ref().is_some_and(|c| !c.admits_restart(&path)) {
                    retry_at = Instant::now() + Duration::from_secs(1);
                    continue;
                }
                restarts.push_back(Instant::now());
                epoch = epoch.checked_add(1).context("epoch")?;
                retry_at = Instant::now() + Duration::from_millis(200 * restarts.len() as u64);
                if let Ok(new) = Engine::new(&path, epoch) {
                    engine = new;
                    if !stdio::enabled() {
                        println!(
                            "{}",
                            json!({"event":"recovered","epoch":epoch,"pid":engine.child.id()})
                        );
                    }
                }
            }
        }
        // Hold at most one interrupted read through one normal recovery
        // attempt. Rebuild it from current state and a fresh nonce. Mutations
        // never enter this path, even with an idempotency key.
        let replayed = interrupted_read.is_some();
        let call = if let Some(call) = interrupted_read.take() {
            call
        } else {
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(c) => c,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return rt.shutdown(),
            }
        };
        if call.reply.is_closed() {
            continue;
        }
        let retryable = !replayed
            && !fenced
            && call.method == "GET"
            && restarts.len() < 5
            && Instant::now() >= retry_at;
        if fenced || engine.child.try_wait()?.is_some() {
            if retryable {
                interrupted_read = Some(call);
                continue;
            }
            let _ = call
                .reply
                .send((503, json!({"error":"worker_unavailable"})));
            continue;
        }
        let mut q = query(&mut rt, engine.epoch, &call, &binding)?;
        if call.method == "GET"
            && let Some(kind) =
                lasso_api::observability::kind(call.target.split('?').next().unwrap_or(""))
        {
            q.services.clear();
            q.audit.clear();
            q.body = if matches!(call.role, Role::Admin | Role::Observer) {
                observability_source::project(&rt, kind, &session)
                    .unwrap_or_else(|_| json!({"observability":{"kind":kind,"available":false}}))
            } else {
                V::Null
            };
        }
        if matches!(
            q.role,
            Role::Lifecycle | Role::Configuration | Role::RuntimeAdmin | Role::Updates
        ) && !engine.extended
        {
            let _ = call
                .reply
                .send((503, json!({"error":"guarded_unavailable"})));
            continue;
        }
        if matches!(q.role, Role::AuditReader | Role::LogReader) && !engine.extended {
            let code = if q.role == Role::AuditReader {
                "audit_unavailable"
            } else {
                "logs_unavailable"
            };
            let _ = call.reply.send((503, json!({"error":code})));
            continue;
        }
        let limit = engine.limit();
        let frame = serde_json::to_vec(&q)?;
        if frame.len() >= limit {
            let _ = call.reply.send((413, json!({"error":"projection_limit"})));
            continue;
        }
        match engine.exchange(&q, frame) {
            Ok(d) => {
                if !call.reply.is_closed() {
                    let reply = if matches!(
                        q.role,
                        Role::Lifecycle | Role::Configuration | Role::RuntimeAdmin | Role::Updates
                    ) && call.body["method"] == "tools/call"
                    {
                        let name = call.body["params"]["name"].as_str().unwrap_or("");
                        if q.method == "POST"
                            && q.target == "/api/mcp"
                            && call.body["jsonrpc"] == "2.0"
                            && (call.body["id"].is_string() || call.body["id"].is_i64())
                            && lasso_api::guarded_tool(q.role, name)
                            && d.status == 200
                            && d.effect.is_none()
                            && d.result == json!({"guardedTool":name})
                        {
                            operations.guarded(&mut rt, &q, &call.body)?
                        } else {
                            (
                                200,
                                json!({"jsonrpc":"2.0","id":call.body["id"],"error":{"code":-32602,"message":"Operation denied"}}),
                            )
                        }
                    } else if let Some((action, id)) = lasso_api::update_http::mutation(&q) {
                        let expected =
                            lasso_api::update_http::authorize(&q).expect("classified update route");
                        if expected.status != 200 {
                            (expected.status, expected.result)
                        } else if q.role != Role::Admin
                            || d.status != 200
                            || d.effect.is_some()
                            || d.result != expected.result
                        {
                            (403, json!({"error":"permission_denied"}))
                        } else {
                            update_http(&mut rt, &q, action, id)?
                        }
                    } else if lasso_api::scheduled::route(&q) {
                        if d.status == 200
                            && d.effect.is_none()
                            && d.result == json!({"scheduledRoute":true})
                        {
                            scheduled.handle(&rt, &q, call.key.as_deref())
                        } else {
                            (d.status, d.result)
                        }
                    } else if let Some(id) = lasso_api::service_config::route(&q.method, &q.target)
                    {
                        if !lasso_api::service_config::allowed(&q)
                            || d.status != 200
                            || d.effect.is_some()
                            || d.result != json!({"serviceConfig":true})
                        {
                            (403, json!({"error":"permission_denied"}))
                        } else if !rt.inventory.services.contains_key(&id) {
                            (404, json!({"error":"unknown_service"}))
                        } else if q.method == "PUT" {
                            rt.save_config_document(&id, &call.body, call.key.as_deref())
                                .unwrap_or_else(|_| (409, json!({"error":"catalog_unavailable"})))
                        } else {
                            match rt.config_document(&id) {
                                Ok(v) => (200, v),
                                Err(_) => (409, json!({"error":"catalog_unavailable"})),
                            }
                        }
                    } else if lasso_api::queue_http::private(&call.target, &call.body) {
                        if lasso_api::queue_http::permitted(&q)
                            && d.status == 200
                            && d.effect.is_none()
                            && d.result == json!({"queueReview":q.method})
                        {
                            q.body = call.body.clone();
                            q.binding = format!(
                                "slrc_{:x}",
                                Sha256::digest(
                                    [q.binding.as_bytes(), b":queue:", &call.actor].concat()
                                )
                            );
                            operations.queue(&mut rt, &q)?
                        } else {
                            (403, json!({"error":"permission_denied"}))
                        }
                    } else if let Some(target) = lasso_api::service_meta::route(&q) {
                        if d.effect.is_some()
                            || d.status != 200
                            || d.result != json!({"serviceMeta":true})
                        {
                            (403, json!({"error":"permission_denied"}))
                        } else if let Some(id) = target {
                            rt.patch_metadata(q.revision, &id, &q.body, call.key.as_deref())
                                .unwrap_or_else(|_| (409, json!({"error":"metadata_unavailable"})))
                        } else {
                            match rt.service_metadata() {
                                Ok(data) => (200, data),
                                Err(_) => (503, json!({"error":"metadata_unavailable"})),
                            }
                        }
                    } else if q.target.split('?').next()
                        == Some("/api/operator/v2/resource-samples")
                    {
                        resource_samples::read(&mut rt, &q, &d)
                    } else if let Some(read) = lasso_api::management_read(&q.target) {
                        if q.role != Role::Admin
                            || q.method != "GET"
                            || d.status != 200
                            || d.effect.is_some()
                            || d.result != json!({"managementRead":read})
                        {
                            (403, json!({"error":"permission_denied"}))
                        } else if read == "registry" {
                            management::registry(&rt)
                                .map(|v| (200, v))
                                .unwrap_or((503, json!({"error":"source_unavailable"})))
                        } else {
                            (200, d.result)
                        }
                    } else if let Some((id, action)) = lasso_api::operator::route(&q) {
                        if d.status == 200
                            && d.effect.is_none()
                            && d.result == json!({"operatorRoute":action,"id":id})
                        {
                            operations.handle(&mut rt, &q, &id, action)?
                        } else {
                            (403, json!({"error":"operation_denied"}))
                        }
                    } else {
                        execute(&mut rt, d, call.key.as_deref())?
                    };
                    let _ = call.reply.send(reply);
                }
            }
            Err(err) => {
                let disconnected = matches!(
                    err.downcast_ref::<mpsc::RecvTimeoutError>(),
                    Some(mpsc::RecvTimeoutError::Disconnected)
                ) || engine.child.try_wait()?.is_some();
                let _ = engine.child.kill();
                let _ = engine.child.wait();
                if retryable && disconnected {
                    interrupted_read = Some(call);
                    continue;
                }
                let _ = call
                    .reply
                    .send((503, json!({"error":"worker_unavailable"})));
            }
        }
    }
}
#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if args.first().is_some_and(|p| p == "--prepare-editor") {
        ensure!(
            args.len() == 4,
            "expected --prepare-editor SOURCE NEW_CATALOG FRESH_WORKSPACE"
        );
        lasso_native::runtime::prepare_catalog(&args[1], &args[2], &args[3])?;
        println!("{}", json!({"prepared":true}));
        return Ok(());
    }
    ensure!(
        (4..=5).contains(&args.len()) && args.iter().all(|p| p.is_absolute()),
        "expected absolute WORKSPACE SERVICES CUSTODIAN ENGINE [ENROLLMENT]"
    );
    let profile = stdio::configured()?;
    let stdio_enabled = profile.is_some();
    let admin = credential("SERVICE_LASSO_API_TOKEN")?;
    let observer = credential("LASSO_OBSERVER_TOKEN")?;
    let mcp = std::env::var_os("LASSO_MCP_READ_TOKEN")
        .map(|_| credential("LASSO_MCP_READ_TOKEN"))
        .transpose()?;
    ensure!(
        mcp != Some(observer) && mcp != Some(admin),
        "MCP requires a distinct identity"
    );
    let audit = std::env::var_os("LASSO_MCP_AUDIT_TOKEN")
        .map(|_| credential("LASSO_MCP_AUDIT_TOKEN"))
        .transpose()?;
    ensure!(
        audit.is_none_or(|a| a != admin && a != observer && Some(a) != mcp),
        "audit requires a distinct identity"
    );
    ensure!(admin != observer, "roles require distinct credentials");
    let logs = std::env::var_os("LASSO_MCP_LOG_TOKEN")
        .map(|_| credential("LASSO_MCP_LOG_TOKEN"))
        .transpose()?;
    ensure!(
        logs.is_none_or(|k| ![Some(admin), Some(observer), audit, mcp].contains(&Some(k))),
        "logs require a distinct identity"
    );
    let lifecycle = std::env::var_os("LASSO_MCP_LIFECYCLE_TOKEN")
        .map(|_| credential("LASSO_MCP_LIFECYCLE_TOKEN"))
        .transpose()?;
    let updates_token = std::env::var_os("LASSO_MCP_UPDATE_TOKEN")
        .map(|_| credential("LASSO_MCP_UPDATE_TOKEN"))
        .transpose()?;
    let runtime_admin = std::env::var_os("LASSO_MCP_RUNTIME_TOKEN")
        .map(|_| credential("LASSO_MCP_RUNTIME_TOKEN"))
        .transpose()?;
    let configuration = std::env::var_os("LASSO_MCP_CONFIG_TOKEN")
        .map(|_| credential("LASSO_MCP_CONFIG_TOKEN"))
        .transpose()?;
    let reserved: Vec<_> = [
        profile.as_ref().map(|v| v.credential_digest),
        Some(admin),
        Some(observer),
        audit,
        mcp,
        logs,
        lifecycle,
        configuration,
        runtime_admin,
        updates_token,
    ]
    .into_iter()
    .flatten()
    .collect();
    ensure!(
        reserved
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            == reserved.len(),
        "distinct role credentials required"
    );
    let broker = management::Broker::enrolled(&reserved)?;
    // The production default matches LOCAL_OPERATOR_SESSION_TTL_MS. Operators
    // may shorten, never extend, the absolute lifetime (also used by CI).
    let session_seconds = std::env::var("LASSO_BROWSER_SESSION_TTL_SECONDS")
        .ok()
        .map(|s| s.parse::<u64>())
        .transpose()?
        .unwrap_or(43200);
    ensure!(
        (1..=43200).contains(&session_seconds),
        "invalid browser session lifetime"
    );
    let sessions =
        std::sync::Arc::new(browser::Sessions::new(Duration::from_secs(session_seconds)));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let host = listener.local_addr()?.to_string();
    let (sender, rx) = mpsc::sync_channel(16);
    let (shutdown, stop) = mpsc::channel();
    let input_sender = sender.clone();
    thread::spawn(move || {
        if let Some(profile) = profile {
            let _ = profile.serve(input_sender);
        } else {
            let _ = std::io::Read::read(&mut std::io::stdin(), &mut [0u8; 1]);
        }
        let _ = shutdown.send(());
    });
    let binding = format!(
        "{:x}",
        Sha256::digest(
            [
                args[0].canonicalize()?.as_os_str().as_encoded_bytes(),
                &admin
            ]
            .concat()
        )
    );
    let ingress = ingress::Viewer::configured()?.map(std::sync::Arc::new);
    let challenge = ingress.as_ref().map(|v| v.challenge.clone());
    let writable = match std::env::var("LASSO_WRITABLE_CATALOG") {
        Ok(v) if v == "1" => true,
        Ok(_) => anyhow::bail!("invalid writable catalog opt-in"),
        Err(std::env::VarError::NotPresent) => false,
        Err(e) => return Err(e.into()),
    };
    let origin = host.clone();
    let session = observability_source::Session::new(format!("http://{host}"))?;
    let mut worker = tokio::task::spawn_blocking(move || {
        let (mut rt, scheduled) =
            Runtime::open_checked(&args[0], &args[1], &args[2], writable, |rt| {
                operations::Operations::load(rt)?;
                lasso_api::scheduled::Scheduled::open(rt)
            })?;
        let operations = operations::Operations::open(&mut rt)?;
        let (channel, engine, path) = if let Some(config) = args.get(4) {
            let (channel, engine, path) =
                updates::Channel::open(config, &args[0], &args[1], &args[3])?;
            (Some(channel), engine, path)
        } else {
            (None, Engine::new(&args[3], 1)?, args[3].clone())
        };
        rt.apply_startup()?;
        let mut ready = json!({"event":"ready","api":format!("http://{origin}"),"pid":engine.child.id(),"epoch":engine.epoch});
        if let Some(value) = challenge {
            ready["viewerChallenge"] = json!(value);
        }
        if !stdio_enabled {
            println!("{ready}");
        }
        actor(
            rt,
            path,
            engine,
            channel,
            rx,
            stop,
            OwnerIdentity {
                binding,
                session,
                operations,
                scheduled,
            },
        )
    });
    let app = Router::new()
        .fallback(handler)
        .layer(axum::extract::DefaultBodyLimit::max(65536))
        .with_state(App {
            ingress,
            broker,
            sender,
            admin,
            observer,
            mcp,
            audit,
            logs,
            lifecycle,
            configuration,
            sessions,
            runtime_admin,
            updates_token,
            host,
        });
    tokio::select! {v=&mut worker=>v?, r=axum::serve(listener,app).into_future()=>{r?;worker.await?}}
}

#[cfg(test)]
mod editor_projection_tests {
    use super::*;
    #[test]
    fn managed_http_requires_exact_single_observation_and_complete_valid_shape() {
        let manifest = json!({"id":"demo","ports":{"service":4091},"healthchecks":[
          {"type":"process"},{"type":"http","url":"http://127.0.0.1:${SERVICE_PORT}/health"}]});
        let observed = Some((200, 503));
        let valid = managed_checks(&manifest, observed).unwrap();
        assert_eq!(
            valid[1],
            json!({"id":"http","required":true,"expected":200,"actual":503})
        );
        assert!(managed_checks(&manifest, None).is_none());
        assert!(managed_checks(&manifest, Some((201, 200))).is_none());
        for (key, value) in [
            ("url", json!("http://127.0.0.1:4001/")),
            ("url", json!("https://example.invalid/")),
            ("required", json!(false)),
            ("timeout", json!(0)),
            ("id", json!("/private")),
            ("cookies", json!({})),
        ] {
            let mut m = manifest.clone();
            m["healthchecks"][1][key] = value;
            assert!(managed_checks(&m, observed).is_none());
        }
        for tail in [
            manifest["healthchecks"][1].clone(),
            json!({"type":"process","command":"private"}),
        ] {
            let mut m = manifest.clone();
            m["healthchecks"].as_array_mut().unwrap().push(tail);
            assert!(managed_checks(&m, observed).is_none());
        }
    }
    #[test]
    fn diagnostic_admits_entire_manifest_before_probing() {
        let bounded = json!({"healthchecks":vec![json!({"type":"process"});16]});
        assert_eq!(process_checks(&bounded).unwrap().len(), 16);
        let mut huge = json!({"ports":{}});
        for i in 0..129 {
            huge["ports"][format!("p{i}")] = json!(1234);
        }
        for m in [
            huge,
            json!({"ports":{"a":123},"healthchecks":vec![json!({"type":"process"});17]}),
            json!({"ports":{"a":123},"healthchecks":[{"type":"process","retries":999999}]}),
            json!({"ports":{"a":123},"healthchecks":[{"type":"process","command":"untrusted"}]}),
            json!({"ports":{"a":123},"healthchecks":[{"type":"process"},{"type":"tcp"}]}),
            json!({"ports":{"a":123},"healthchecks":[{"type":"process","id":"../secret"}]}),
            json!({"ports":{"a":123},"healthchecks":[{"type":"process","required":"false"}]}),
            json!({"ports":{"a":123,"z":65536}}),
            json!({"ports":{"a":123,"z!":1}}),
            json!({"ports":{"a":123},"healthcheck":{"type":"tcp"}}),
            json!({"ports":{"a":123},"portmapping":{}}),
            json!({"ports":{"a":123},"endpoints":[]}),
        ] {
            assert_eq!(
                dependency_profile(&m, false, |_| panic!("unsupported manifest probed")),
                None
            );
        }
        let valid = json!({"ports":{"a":123},"role":"provider"});
        assert_eq!(
            dependency_profile(&valid, true, |_| panic!("running service probed")),
            Some(("provider", None))
        );
        assert_eq!(
            dependency_profile(&valid, false, |port| port == 123),
            Some(("provider", Some(123)))
        );
    }
    #[test]
    fn raw_editor_body_never_crosses_policy_boundary() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("work");
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        let catalog = root.path().join("catalog");
        std::fs::create_dir_all(catalog.join("demo")).unwrap();
        std::fs::write(
            catalog.join("demo/service.json"),
            json!({"id":"demo","name":"Demo"}).to_string(),
        )
        .unwrap();
        // Read projection never launches this file; only its regular identity is needed.
        let custodian = root.path().join("custodian");
        std::fs::write(&custodian, b"fixture").unwrap();
        let mut rt = Runtime::open(&workspace, &catalog, &custodian).unwrap();
        let (reply, _) = oneshot::channel();
        let call = Call {
            stdio: false,
            role: Role::Admin,
            method: "PUT".into(),
            target: "/api/services/demo/config".into(),
            body: json!({"content":"fixture-private-credential","reason":"private-reason"}),
            key: None,
            actor: [0; 32],
            reply,
        };
        let q = query(&mut rt, 1, &call, "binding").unwrap();
        assert_eq!(q.body, json!({"editorIntent":true}));
        let serialized = serde_json::to_string(&q).unwrap();
        assert!(
            !serialized.contains("fixture-private-credential")
                && !serialized.contains("private-reason")
        );
        let review = Call {
            method: "POST".into(),
            target: "/api/operator/actions/record".into(),
            ..call
        };
        let redacted = query(&mut rt, 1, &review, "binding").unwrap();
        assert_eq!(redacted.body, json!({"queueExecution":true}));
        assert!(
            !serde_json::to_string(&redacted)
                .unwrap()
                .contains("private-reason")
        );
        rt.shutdown().unwrap();
    }
}
