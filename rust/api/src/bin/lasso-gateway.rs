#[path = "../browser.rs"]
mod browser;
#[path = "../capacity.rs"]
mod capacity;
#[path = "../command_owner.rs"]
mod command_owner;
#[path = "../declarations.rs"]
mod declarations;
#[path = "../doctor_operations.rs"]
mod doctor_operations;
#[path = "../gateway_startup.rs"]
mod gateway_startup;
#[path = "../history_reads.rs"]
mod history_reads;
#[path = "../http_history.rs"]
mod http_history;
#[path = "../ingress.rs"]
mod ingress;
#[path = "../management.rs"]
mod management;
#[path = "../native_proof.rs"]
mod native_proof;
#[path = "../observability_source.rs"]
mod observability_source;
#[path = "../operations.rs"]
mod operations;
#[path = "../os_identity.rs"]
mod os_identity;
#[path = "../resource_samples.rs"]
mod resource_samples;
#[path = "../restart_doctor_operations.rs"]
mod restart_doctor_operations;
#[path = "../routes.rs"]
mod routes;
#[path = "../stdio.rs"]
mod stdio;
// Stable local listener and workspace owner. Policy children receive only sanitized requests.
#[path = "../updates.rs"]
mod updates;

#[path = "../setup_http.rs"]
mod setup_http;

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
    fn new(
        path: &Path,
        epoch: u64,
        guard: Option<(&Path, &lasso_native::runtime::WorkerGuard)>,
    ) -> Result<Self> {
        let mut command = Command::new(path);
        command
            .arg(epoch.to_string())
            .env_clear()
            .env(wire::NEGOTIATE, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some((root, binding)) = guard {
            command
                .env("LASSO_PRIVATE_GUARD_ROOT", root)
                .env("LASSO_PRIVATE_GUARD_TOKEN", &binding.token)
                .env(
                    "LASSO_PRIVATE_GUARD_ID",
                    binding
                        .identity
                        .as_deref()
                        .context("worker guard identity")?,
                );
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // The gateway owns shutdown; console break cannot kill its worker early.
            command.creation_flags(0x00000200); // CREATE_NEW_PROCESS_GROUP
        }
        let mut child = command.spawn()?;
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
        let mut expected = json!({"protocol":1,"epoch":epoch,"pid":engine.child.id()});
        if let Some((_, binding)) = guard {
            expected["guard"] = json!(
                binding
                    .identity
                    .as_deref()
                    .context("worker guard identity")?
            );
        }
        let mut extended = expected.clone();
        extended["maxFrame"] = json!(wire::MAX);
        extended["auditReader"] = json!(true);
        engine.extended = ready == extended;
        ensure!(
            engine.extended || ready == expected,
            "unexpected worker identity"
        );
        select_limit
            .send(engine.limit())
            .map_err(|_| anyhow::anyhow!("policy reader closed"))?;
        Ok(engine)
    }
    fn launch(
        path: &Path,
        epoch: u64,
        rt: &mut Runtime,
        locator: Option<&lasso_state::NativeInstance>,
    ) -> Result<Self> {
        let Some(locator) = locator else {
            return Self::new(path, epoch, None);
        };
        let mut random = [0u8; 32];
        getrandom::fill(&mut random).map_err(|_| anyhow::anyhow!("worker guard entropy"))?;
        let token = random.iter().map(|b| format!("{b:02x}")).collect();
        let binding = rt.prepare_worker_guard(locator, token)?;
        let engine = Self::new(path, epoch, Some((rt.workspace_root(), &binding)))?;
        rt.arm_worker_guard(&binding)?;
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
enum Work {
    Request(Box<Call>),
    Login {
        accepted: bool,
        reply: oneshot::Sender<bool>,
    },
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
struct OwnerIdentity<'a> {
    custody: Option<&'a lasso_state::CommandCustody>,
    guarded: bool,
    native_published: bool,
    operations: operations::Operations,
    scheduled: lasso_api::scheduled::Scheduled,
    doctor_auth: doctor_operations::Authorization,
    observer: [u8; 32],
    binding: String,
    session: observability_source::Session,
    trust: lasso_api::trust::TrustState,
}
#[derive(Clone)]
struct App {
    native: native_proof::Slot,
    http_mcp: http_mcp::Mode,
    broker_profile: bool,
    ingress: Option<std::sync::Arc<ingress::Viewer>>,
    broker: Option<std::sync::Arc<management::Broker>>,
    sender: mpsc::SyncSender<Work>,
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
#[path = "../http_mcp.rs"]
mod http_mcp;
fn error(code: u16, message: &str) -> Response {
    (
        StatusCode::from_u16(code).unwrap(),
        Json(json!({"error":message})),
    )
        .into_response()
}
async fn audit_no_store(request: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let audit = request.uri().path() == "/api/audit";
    let mut response = next.run(request).await;
    if audit {
        response
            .headers_mut()
            .insert("cache-control", "no-store".parse().unwrap());
    }
    response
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
    if uri.path() == native_proof::PATH {
        let current = app.native.lock().ok().and_then(|value| value.clone());
        let (status, value) = native_proof::reply(
            method.as_str(),
            &uri.to_string(),
            &bytes,
            headers.contains_key("authorization")
                || headers.contains_key("x-service-lasso-admin-token"),
            current,
            &app.admin,
            &app.observer,
        );
        let mut response = (StatusCode::from_u16(status).unwrap(), Json(value)).into_response();
        response
            .headers_mut()
            .insert("cache-control", "no-store".parse().unwrap());
        return response;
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
                .is_none_or(|s| s.trim().is_empty() || s.len() > 512)
        {
            return error(400, "invalid_request");
        }
        let provided = hash(body["token"].as_str().unwrap().as_bytes());
        let role = if bool::from(app.admin.ct_eq(&provided)) {
            Some(Role::Admin)
        } else if bool::from(app.observer.ct_eq(&provided)) {
            Some(Role::Observer)
        } else {
            None
        };
        let (reply, rx) = oneshot::channel();
        if app
            .sender
            .try_send(Work::Login {
                accepted: role.is_some(),
                reply,
            })
            .is_err()
            || rx.await != Ok(true)
        {
            return error(503, "login_audit_unavailable");
        }
        let Some(role) = role else {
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
        let mut response = if session_role.is_some() {
            app.sessions.revoke(&token);
            Json(json!({"ok":true})).into_response()
        } else {
            error(401, "authentication_required")
        };
        response
            .headers_mut()
            .insert("cache-control", "no-store".parse().unwrap());
        return response;
    }
    if uri.path() == "/api/mcp"
        && let Some(reply) = app.http_mcp.early(&method)
    {
        return reply;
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
    if uri.path() == "/api/mcp" && !app.http_mcp.permits(role) {
        return error(403, "permission_denied");
    }
    let security =
        method == Method::GET && matches!(uri.path(), "/api/runtime/security" | "/api/security");
    let setup =
        app.broker_profile && (security || setup_http::public_route(method.as_str(), uri.path()));
    if security && !setup {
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
        && !setup
        && !(method == Method::GET
            && matches!(uri.path(), "/api/health" | "/api/runtime/capabilities"))
    {
        let mut response = error(401, "authentication_required");
        if uri.path().starts_with("/api/operator/v2/") {
            response
                .headers_mut()
                .insert("cache-control", "no-store".parse().unwrap());
        }
        return response;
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
        .try_send(Work::Request(Box::new(Call {
            stdio: false,
            role,
            method: method.to_string(),
            target: if setup {
                uri.path().into()
            } else {
                uri.to_string()
            },
            body: if setup { V::Null } else { body },
            actor: viewer.unwrap_or(token),
            key,
            reply,
        })))
        .is_err()
    {
        return error(503, "busy");
    }
    if setup {
        let mut response = match rx.await {
            Ok((status, value)) => (
                StatusCode::from_u16(status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
                Json(value),
            )
                .into_response(),
            Err(_) => error(503, "setup_source_unavailable"),
        };
        response
            .headers_mut()
            .insert("cache-control", "no-store".parse().unwrap());
        return response;
    }
    match rx.await {
        Ok((200, value))
            if method == Method::GET
                && lasso_api::management_read(&uri.to_string()).is_some_and(|read| {
                    matches!(read, "broker" | "telemetry")
                        && lasso_api::management_allowed(role, read)
                        && value == json!({"managementRead":read})
                }) =>
        {
            match &app.broker {
                Some(b) => b.read(value["managementRead"] == "telemetry").await,
                None => error(503, "broker_unavailable"),
            }
        }
        Ok((status, value)) => {
            let mut response = (
                StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                Json(value),
            )
                .into_response();
            if uri.path().starts_with("/api/operator/v2/")
                || matches!(uri.path(), "/api/runtime/settings/startup" | "/api/audit")
            {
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
fn current_log_http(rt: &mut Runtime, q: &Query, target: &str) -> (u16, V) {
    let Some(mut selection) = lasso_api::current_logs::parse(target).filter(|s| s.path == q.target)
    else {
        return (400, json!({"error":"invalid_request"}));
    };
    if !rt.inventory.services.contains_key(&selection.service)
        && !selection.service.starts_with('@')
    {
        let alias = format!("@{}", selection.service);
        if rt.inventory.services.contains_key(&alias) {
            selection.service = alias;
        }
    }
    if !rt.inventory.services.contains_key(&selection.service) {
        return (404, json!({"error":"unknown_service"}));
    }
    let window = if rt.running(&selection.service) {
        match rt.private_output(&selection.service) {
            Ok(snapshot) => snapshot.output,
            Err(_) => return (503, json!({"error":"logs_unavailable"})),
        }
    } else {
        None
    };
    let service_root = rt.inventory.root.join(&selection.service);
    let stdin = json!({"available":false,"reason":"The runtime has not advertised a safe stdin channel for this service.","policy":"unavailable"});
    selection.project(
        window.as_ref(),
        &service_root.to_string_lossy(),
        rt.workspace_root().to_str(),
        stdin,
    )
}

fn query(rt: &mut Runtime, epoch: u64, call: &Call, binding: &str) -> Result<Query> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("entropy"))?;
    let request_id = format!("{:032x}", u128::from_be_bytes(bytes));
    let mut services = Vec::new();
    if lasso_api::current_logs::endpoint(&call.target).is_some() {
        // Keep the private selector out of worker frames.
    } else if (call.method == "GET"
        && matches!(
            call.target.split('?').next(),
            Some("/api/health" | "/api/operator/v2/health-check-samples")
        ))
        || lasso_api::runtime_control::route(&call.method, &call.target)
    {
        // Health and history reads do not trigger fresh service checks.
    } else if lasso_api::restart_doctor::claimed(rt, &call.target, &call.body) {
        if let Some((
            id,
            lasso_api::restart_doctor::Kind::Preview | lasso_api::restart_doctor::Kind::Execute,
        )) = lasso_api::restart_doctor::select(&call.method, &call.target, &call.body)
            && rt.inventory.services.contains_key(&id)
        {
            services.push(json!({"id":id}));
        }
    } else if lasso_api::doctor::claimed(&call.target, &call.body) {
        if let Some((id, lasso_api::doctor::Kind::Preview | lasso_api::doctor::Kind::Execute)) =
            lasso_api::doctor::select(&call.method, &call.target, &call.body)
            && rt.inventory.services.contains_key(&id)
        {
            services.push(json!({"id":id}));
        }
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
    } else if call.role == Role::AuditReader
        && lasso_api::trust::route(&call.method, &call.target).is_none()
    {
        services.extend(rt.inventory.services.keys().map(|id| json!({"id":id})));
    } else if call.role != Role::Anonymous
        || (call.method == "GET"
            && call.target.split('?').next() == Some("/api/runtime/capabilities"))
    {
        let rows = rt.dispatch(Request {
            action: "list".into(),
            generation: None,
            service_id: None,
            offline: true,
        })?;
        for status in rows.as_array().context("status")? {
            let id = status["serviceId"].as_str().context("service")?;
            let m = &rt.inventory.services[id];
            let dependencies = if call.target.split('?').next().is_some_and(|path| {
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
            let occupied = if call.role == Role::McpReader
                && status["running"] != true
                && ((call.body["method"] == "tools/call"
                    && call.body["params"]["name"] == "service_lasso_dependency_status")
                    || (call.body["method"] == "resources/read"
                        && call.body["params"]["uri"]
                            .as_str()
                            .is_some_and(|s| s.ends_with("/dependencies"))))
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
            let mut row = json!({"id":id,"name":display(&m["name"],id),"description":display(&m["description"],""),"enabled":m["enabled"]!=false,"dependencies":dependencies,"source":"manifest","status":"discovered","role":if m["role"]=="provider"{"provider"}else{"service"},"version":m["version"].as_str().map(|_|display(&m["version"],"")),"ports":m["ports"].as_object().cloned().unwrap_or_default(),"providerRequirements":[],"lifecycle":status});
            for key in [
                "trust",
                "publisherCertificate",
                "publisherId",
                "publisher",
                "publisherName",
                "keyId",
                "certificate",
                "certFingerprint",
                "fingerprint",
                "certValidFrom",
                "certExpiresAt",
                "notBefore",
                "notAfter",
                "certStatus",
                "certificateStatus",
                "certScope",
                "approvalStatus",
                "trustStatus",
                "approvalMethod",
                "allowInsecureExecution",
                "allowInsecureUpdates",
                "revoked",
                "certKind",
                "certificateKind",
                "subject",
                "issuer",
                "serial",
                "eku",
                "spkiFingerprint",
                "certificatePem",
                "certPem",
                "pem",
            ] {
                if let Some(value) = m.get(key) {
                    row[key] = value.clone();
                }
            }
            services.push(row);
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
        target: lasso_api::current_logs::endpoint(&call.target)
            .unwrap_or(&call.target)
            .to_owned(),
        body: if lasso_api::current_logs::endpoint(&call.target).is_some() {
            V::Null
        } else if lasso_api::restart_doctor::claimed(rt, &call.target, &call.body) {
            json!({"restartDoctorRequest":lasso_api::restart_doctor::request_shape(&call.method,&call.target,&call.body)})
        } else if lasso_api::doctor::claimed(&call.target, &call.body) {
            json!({"doctorRequest":lasso_api::doctor::request_shape(&call.method,&call.target,&call.body)})
        } else if lasso_api::service_meta::operator_target(&call.target).is_some() {
            V::Null
        } else if lasso_api::queue_http::private(&call.target, &call.body) {
            json!({"queueExecution":true})
        } else if lasso_api::service_config::route(&call.method, &call.target).is_some()
            || call.target.contains("/config/backups/")
            || call
                .target
                .split('?')
                .next()
                .is_some_and(|p| p.ends_with("/config-preview"))
        {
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
    rx: mpsc::Receiver<Work>,
    stop: mpsc::Receiver<()>,
    identity: OwnerIdentity<'_>,
) -> Result<()> {
    let OwnerIdentity {
        binding,
        session,
        doctor_auth,
        observer,
        custody,
        guarded,
        native_published,
        mut operations,
        mut scheduled,
        mut trust,
    } = identity;
    let mut doctors = doctor_operations::Doctors::default();
    let mut next = Instant::now();
    let mut restart_doctors = restart_doctor_operations::Restarts::default();
    let restart_auth = restart_doctor_operations::Authorization {
        admin: doctor_auth.admin,
        sessions: doctor_auth.sessions.clone(),
    };
    let mut history = history_reads::Pages::default();
    let mut fleet_pages = lasso_api::fleet::Pages::default();
    let schedule_binding = lasso_api::scheduled::owner_binding(&binding);
    let mut retire_at = Instant::now() + Duration::from_secs(60);
    let mut fenced = false;
    let mut pending_commands = command_owner::Pending::default();
    let mut interrupted_read = None;
    let mut restarts = std::collections::VecDeque::new();
    let mut epoch = engine.epoch;
    let mut retry_at = Instant::now();
    loop {
        if let Some(custody) = &custody
            && let Err(error) = custody.verify()
        {
            restart_doctors.shutdown(&mut rt, engine.epoch, &restart_auth)?;
            doctors.shutdown(&mut rt, engine.epoch, &doctor_auth)?;
            rt.shutdown()?;
            return Err(error.into());
        }
        if stop.try_recv().is_ok() {
            restart_doctors.shutdown(&mut rt, engine.epoch, &restart_auth)?;
            doctors.shutdown(&mut rt, engine.epoch, &doctor_auth)?;
            rt.shutdown()?;
            if guarded {
                drop(engine);
                rt.retire_stopped_worker_instance(
                    session.native().context("native binding unavailable")?,
                )?;
            } else if custody.is_none() && native_published {
                rt.retire_stopped_instance(
                    session.native().context("native binding unavailable")?,
                )?;
            }
            return Ok(());
        }
        pending_commands.tick(
            &mut rt,
            !fenced && engine.child.try_wait()?.is_none(),
            &doctor_auth,
        )?;
        operations.reconcile_selected(&mut rt)?;
        if Instant::now() >= next {
            operations.poll_selected(
                &mut rt,
                (!fenced && engine.child.try_wait()?.is_none()).then_some(engine.epoch),
                &doctor_auth,
            )?;
            restart_doctors.tick(
                &mut rt,
                engine.epoch,
                !fenced && engine.child.try_wait()?.is_none(),
                &restart_auth,
            )?;
            doctors.tick(
                &mut rt,
                engine.epoch,
                !fenced && engine.child.try_wait()?.is_none(),
                &doctor_auth,
            )?;
            if !doctors.active()
                && !restart_doctors.active()
                && !rt.commands_pending()
                && !operations.setup_active()
            {
                rt.tick()?;
            }
            if !fenced
                && !restart_doctors.active()
                && engine.child.try_wait()?.is_none()
                && !doctors.active()
                && !rt.commands_pending()
                && !operations.setup_active()
            {
                operations.dispatch_due(&mut rt, engine.epoch, |q| {
                    let name = &q.body["params"]["name"];
                    engine.extended
                        && engine.decide(q).is_ok_and(|d| {
                            d.status == 200
                                && d.effect.is_none()
                                && d.result == json!({"guardedTool":name})
                        })
                })?;
            }
            if !fenced
                && !restart_doctors.active()
                && engine.child.try_wait()?.is_none()
                && !doctors.active()
                && !operations.setup_active()
            {
                scheduled.tick(&mut rt, &schedule_binding, |q| {
                    let mut q = q.clone();
                    q.epoch = engine.epoch;
                    engine.decide(&q)
                })?;
            }
            if !doctors.active()
                && !restart_doctors.active()
                && !rt.commands_pending()
                && !operations.setup_active()
                && Instant::now() >= retire_at
            {
                operations.retire(&mut rt)?;
                retire_at = Instant::now() + Duration::from_secs(60);
            }
            next = Instant::now() + Duration::from_millis(250)
        }
        if !fenced
            && !doctors.active()
            && !restart_doctors.active()
            && !rt.commands_pending()
            && !operations.setup_active()
            && let Some(channel) = channel.as_mut()
            && channel
                .tick(
                    &mut engine,
                    &mut path,
                    &mut epoch,
                    &mut rt,
                    if guarded { session.native() } else { None },
                )
                .is_err()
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
            if !fenced
                && !doctors.active()
                && !restart_doctors.active()
                && !rt.commands_active()
                && !operations.setup_active()
                && restarts.len() < 5
                && Instant::now() >= retry_at
            {
                if channel.as_ref().is_some_and(|c| !c.admits_restart(&path)) {
                    retry_at = Instant::now() + Duration::from_secs(1);
                    continue;
                }
                restarts.push_back(Instant::now());
                epoch = epoch.checked_add(1).context("epoch")?;
                retry_at = Instant::now() + Duration::from_millis(200 * restarts.len() as u64);
                if let Ok(new) = Engine::launch(
                    &path,
                    epoch,
                    &mut rt,
                    if guarded { session.native() } else { None },
                ) {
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
                Ok(Work::Request(call)) => *call,
                Ok(Work::Login { accepted, reply }) => {
                    let written = !fenced && rt.record_login(accepted).is_ok();
                    let _ = reply.send(written);
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => {
                    restart_doctors.shutdown(&mut rt, engine.epoch, &restart_auth)?;
                    doctors.shutdown(&mut rt, engine.epoch, &doctor_auth)?;
                    return rt.shutdown();
                }
            }
        };
        if call.reply.is_closed() {
            continue;
        }
        if rt.broker_profile() {
            let status = rt.broker_setup_state();
            if let Some(result) = setup_http::project(&call, &status) {
                let _ = call.reply.send(result);
                continue;
            }
            if !matches!(status, Ok(lasso_state::BrokerSetupState::Initialized)) {
                let _ = call.reply.send((403, json!({"error":"setup_required"})));
                continue;
            }
        }
        let readonly_rpc = call.method == "POST"
            && call.target == "/api/mcp"
            && (matches!(
                call.role,
                Role::McpReader | Role::AuditReader | Role::LogReader
            ) || matches!(
                call.body["method"].as_str(),
                Some(
                    "initialize"
                        | "notifications/initialized"
                        | "tools/list"
                        | "resources/list"
                        | "resources/templates/list"
                )
            ));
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
        if call.target.split('?').next() == Some("/api/audit") {
            let reply = if call.stdio || !matches!(call.role, Role::Admin | Role::Observer) {
                (403, json!({"error":"permission_denied"}))
            } else if call.method != "GET" {
                (405, json!({"error":"method_not_allowed"}))
            } else {
                match rt.lifecycle_events() {
                    Ok(mut events) => {
                        events.extend(trust.audit_events().iter().cloned());
                        (200, lasso_api::audit_http::page(events, &call.target))
                    }
                    Err(_) => (503, json!({"error":"source_unavailable"})),
                }
            };
            let _ = call.reply.send(reply);
            continue;
        }
        if call.target.split('?').next() == Some("/api/runtime/settings/startup") {
            let reply = if call.stdio || !matches!(call.role, Role::Admin | Role::Observer) {
                (403, json!({"error":"permission_denied"}))
            } else if call.method != "GET" {
                (405, json!({"error":"method_not_allowed"}))
            } else {
                match rt.observed_autostart() {
                    Ok(enabled) => (
                        200,
                        json!({"startup":{"schema":"service-lasso.runtime-startup-settings.v1","autostart":enabled}}),
                    ),
                    Err(_) => (503, json!({"error":"source_unavailable"})),
                }
            };
            let _ = call.reply.send(reply);
            continue;
        }
        let mut q = query(&mut rt, engine.epoch, &call, &binding)?;
        trust.apply_to_query(&mut q);
        if lasso_api::trust::route(&q.method, &q.target).is_some() {
            if lasso_api::trust::is_certificates(&q.method, &q.target) {
                q.body = json!({"trustSource":{"certificates":lasso_api::trust::capture_tls_certificates_for(rt.workspace_root(), &rt.inventory.root)}});
            }
            if let Some(decision) = trust.handle(&q) {
                let _ = call.reply.send((decision.status, decision.result));
            } else {
                let _ = call.reply.send((404, json!({"error":"unsupported_route"})));
            }
            continue;
        }
        let start_auto_event = if let Some(id) =
            lasso_api::trust::start_service_id(&q.method, &q.target)
            && q.role == Role::Admin
            && call.body.get("autoApprove").and_then(V::as_bool) == Some(true)
        {
            match trust.prepare_start(&mut q, &id, &call.body) {
                Ok(event) => event,
                Err((status, value)) => {
                    let _ = call.reply.send((status, value));
                    continue;
                }
            }
        } else {
            None
        };
        let command_route = command_owner::handles(&rt, &q);
        let selected_control = lasso_api::operator::route(&q).is_some_and(|(id, action)| {
            (matches!(action, "read" | "cancel") && operations.owns_selected(&id))
                || (action == "execute" && operations.selected_replay(&q, &call.actor, &call.body))
        });
        if (doctors.active()
            || restart_doctors.active()
            || rt.commands_pending()
            || operations.setup_active())
            && !selected_control
            && !(rt.commands_pending()
                && !doctors.active()
                && !restart_doctors.active()
                && !operations.setup_active()
                && scheduled
                    .cooperative_replay(&rt, &q, call.key.as_deref(), &call.body)
                    .is_some())
            && !(rt.commands_pending()
                && !doctors.active()
                && !restart_doctors.active()
                && !operations.setup_active()
                && call.method == "POST"
                && call.target.starts_with("/api/native/v3/workflows/")
                && call.target.ends_with("/cancel"))
            && !(command_route
                && !operations.setup_active()
                && (!doctors.active() || call.target.starts_with("/api/native/command-runs/")))
            && (call.role == Role::Admin
                || (call.target == "/api/mcp"
                    && matches!(
                        call.role,
                        Role::Lifecycle | Role::Configuration | Role::RuntimeAdmin | Role::Updates
                    )))
            && call.method != "GET"
            && !lasso_api::doctor::claimed(&call.target, &call.body)
            && !lasso_api::restart_doctor::claimed(&rt, &call.target, &call.body)
            && !readonly_rpc
        {
            let reply = if call.target == "/api/mcp" {
                let id = if call.body["id"].is_i64()
                    || call.body["id"].as_str().is_some_and(|s| s.len() <= 128)
                {
                    call.body["id"].clone()
                } else {
                    V::Null
                };
                (
                    200,
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"Doctor owner busy"}}),
                )
            } else {
                (409, json!({"error":"doctor_busy"}))
            };
            let _ = call.reply.send(reply);
            continue;
        }
        if let Some((id, kind)) = lasso_api::doctor::select(&call.method, &call.target, &call.body)
        {
            q.body["doctorSource"] = lasso_api::doctor::capture(&rt, &q, &id, kind);
            if kind == lasso_api::doctor::Kind::Preview
                && (operations.effects_pending() || rt.commands_pending())
            {
                q.body["doctorSource"]["available"] = json!(false);
                q.body["doctorSource"]["commitment"] = V::Null;
            }
        }
        if let Some((id, kind)) =
            lasso_api::restart_doctor::select(&call.method, &call.target, &call.body)
        {
            let source = lasso_api::restart_doctor::capture(&mut rt, &q, &id, kind);
            q.body["restartDoctorSource"] = source;
            if operations.effects_pending() && kind == lasso_api::restart_doctor::Kind::Preview {
                q.body["restartDoctorSource"]["available"] = json!(false);
                q.body["restartDoctorSource"]["commitment"] = V::Null;
            }
        }
        if call.method == "GET"
            && let Some(id) = call
                .target
                .strip_prefix("/api/operator/v2/services/")
                .and_then(|s| s.strip_suffix("/lifecycle-availability"))
        {
            let id = id.replace("%40", "@");
            if rt
                .inventory
                .services
                .get(&id)
                .is_some_and(|m| m["doctor"]["enabled"] == true)
            {
                let available =
                    !operations.effects_pending() && rt.restart_doctor_binding(&id).is_ok();
                q.body["restartDoctorAvailability"] = json!({"id":id,"available":available});
            }
        }
        if command_route {
            q.body = V::Null;
        }

        if lasso_api::fleet::route(&q).is_some() {
            q.body = json!({"fleetSource":lasso_api::fleet::capture(&rt,&q,&mut fleet_pages,&call.actor),"requestShape":lasso_api::fleet::request_shape(&call.body,matches!(lasso_api::fleet::route(&q),Some(Ok(lasso_api::fleet::Route::Execute))))});
        }
        if call.method == "GET"
            && let Some(kind) =
                lasso_api::observability::kind(call.target.split('?').next().unwrap_or(""))
        {
            q.services.clear();
            q.audit.clear();
            q.body = if matches!(call.role, Role::Admin | Role::Observer) {
                observability_source::project(&mut rt, kind, &session)
                    .unwrap_or_else(|_| json!({"observability":{"kind":kind,"available":false}}))
            } else {
                V::Null
            };
        }
        if lasso_api::runtime_control::route(&call.method, &call.target) {
            q.body = lasso_api::runtime_control::project(call.role, &call.body, session.native());
            q.services.clear();
            q.audit.clear();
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
        if let Some(path) = lasso_api::current_logs::endpoint(&call.target) {
            q.target = path.to_owned();
            q.services.clear();
            q.audit.clear();
            q.body = V::Null;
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
                    if command_route {
                        if (doctors.active()
                            || restart_doctors.active()
                            || operations.effects_pending())
                            && !q.target.starts_with("/api/native/command-runs/")
                        {
                            let _ = call.reply.send((409, json!({"error":"doctor_busy"})));
                            continue;
                        }
                        if d.status == 200
                            && d.effect.is_none()
                            && d.result == json!({"scheduledRoute":true})
                            && q.role == Role::Admin
                            && !fenced
                            && engine.child.try_wait()?.is_none()
                        {
                            let actor = call.actor;
                            let mut call = Some(call);
                            if doctor_auth
                                .with_admin(&actor, || {
                                    pending_commands.accept(
                                        &mut rt,
                                        &q,
                                        call.take().expect("owned call"),
                                    );
                                })
                                .is_none()
                            {
                                let _ = call
                                    .expect("unadmitted call")
                                    .reply
                                    .send((403, json!({"error":"permission_denied"})));
                            }
                        } else {
                            let _ = call.reply.send((403, json!({"error":"permission_denied"})));
                        }
                        continue;
                    }
                    if lasso_api::current_logs::endpoint(&q.target).is_some() {
                        let expected = lasso_api::current_logs::policy(&q);
                        let reply = if call.stdio {
                            (403, json!({"error":"permission_denied"}))
                        } else if d.effect.is_some()
                            || d.status != expected.status
                            || d.result != expected.result
                        {
                            (503, json!({"error":"policy_unavailable"}))
                        } else if expected.status != 200 {
                            (expected.status, expected.result)
                        } else {
                            let mut project = || current_log_http(&mut rt, &q, &call.target);
                            let projected = if q.role == Role::Admin {
                                doctor_auth.with_admin(&call.actor, project)
                            } else if bool::from(observer.ct_eq(&call.actor)) {
                                Some(project())
                            } else {
                                doctor_auth
                                    .sessions
                                    .with_role(&call.actor, Role::Observer, project)
                            };
                            projected.unwrap_or_else(|| {
                                (401, json!({"error":"authentication_required"}))
                            })
                        };
                        let _ = call.reply.send(reply);
                        continue;
                    }
                    let mut shutdown_requested = false;
                    let mut reply = if lasso_api::runtime_control::route(&q.method, &q.target) {
                        let expected = lasso_api::runtime_control::authorize(&q);
                        if expected.status != 200 {
                            (expected.status, expected.result)
                        } else if d.status != 200
                            || d.effect.is_some()
                            || d.result != expected.result
                        {
                            (403, json!({"error":"permission_denied"}))
                        } else {
                            let instance =
                                session.native().context("native binding unavailable")?;
                            if rt
                                .confirm_shutdown(
                                    q.revision,
                                    instance,
                                    &call
                                        .actor
                                        .iter()
                                        .map(|b| format!("{b:02x}"))
                                        .collect::<String>(),
                                    &q.request_id,
                                )
                                .is_err()
                            {
                                (503, json!({"error":"shutdown_unavailable"}))
                            } else {
                                shutdown_requested = true;
                                (202, json!({"ok":true,"action":"shutdown","accepted":true}))
                            }
                        }
                    } else if matches!(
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
                            if rt.commands_pending() {
                                if let Some(id) = scheduled.cooperative_replay(
                                    &rt,
                                    &q,
                                    call.key.as_deref(),
                                    &call.body,
                                ) {
                                    (202, json!({"runId":id}))
                                } else {
                                    scheduled.handle(&mut rt, &q, call.key.as_deref())
                                }
                            } else {
                                scheduled.handle(&mut rt, &q, call.key.as_deref())
                            }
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
                    } else if let Some(id) = lasso_api::service_meta::operator_target(&q.target) {
                        if !lasso_api::service_meta::allowed(&q)
                            || d.status != 200
                            || d.effect.is_some()
                            || d.result != json!({"operatorMeta":id,"method":q.method})
                        {
                            (403, json!({"error":"permission_denied"}))
                        } else if q.target.contains('?') {
                            (400, json!({"error":"invalid_request"}))
                        } else {
                            match rt
                                .operator_metadata(&id, (q.method == "PATCH").then_some(&call.body))
                            {
                                Ok((200, data)) => operations::envelope(&q, data),
                                Ok(reply) => reply,
                                Err(_) => (503, json!({"error":"source_unavailable"})),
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
                    } else if q.target.split('?').next()
                        == Some("/api/operator/v2/health-check-samples")
                    {
                        http_history::read(&rt, &q, &d)
                    } else if let Some(read) = lasso_api::management_read(&q.target) {
                        if !lasso_api::management_allowed(q.role, read)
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
                    } else if lasso_api::restart_doctor::claimed(&rt, &call.target, &call.body) {
                        let expected = lasso_api::restart_doctor::decide(&q)
                            .context("restart policy source missing")?;
                        if d.status != expected.status
                            || d.result != expected.result
                            || d.effect.is_some()
                            || !restart_auth.allows(&call.actor)
                        {
                            (403, json!({"error":"permission_denied"}))
                        } else if expected.status != 200 {
                            (expected.status, expected.result)
                        } else if operations.effects_pending()
                            && lasso_api::restart_doctor::select(
                                &call.method,
                                &call.target,
                                &call.body,
                            )
                            .is_some_and(|(_, kind)| {
                                matches!(
                                    kind,
                                    lasso_api::restart_doctor::Kind::Preview
                                        | lasso_api::restart_doctor::Kind::Execute
                                )
                            })
                        {
                            (409, json!({"error":"operation_busy"}))
                        } else {
                            restart_doctors.handle(
                                &mut rt,
                                &q,
                                &call.body,
                                &call.actor,
                                &restart_auth,
                            )?
                        }
                    } else if lasso_api::doctor::claimed(&call.target, &call.body) {
                        let expected = lasso_api::doctor::decide(&q)
                            .context("doctor policy source missing")?;
                        if d.status != expected.status
                            || d.result != expected.result
                            || d.effect.is_some()
                        {
                            (403, json!({"error":"doctor_denied"}))
                        } else if expected.status != 200 {
                            (expected.status, expected.result)
                        } else {
                            if (operations.effects_pending() || rt.commands_pending())
                                && lasso_api::doctor::select(&call.method, &call.target, &call.body)
                                    .is_some_and(|(_, kind)| {
                                        matches!(
                                            kind,
                                            lasso_api::doctor::Kind::Preview
                                                | lasso_api::doctor::Kind::Execute
                                        )
                                    })
                            {
                                (409, json!({"error":"operation_busy"}))
                            } else {
                                doctors.handle(&mut rt, &q, &call.body, &call.actor)?
                            }
                        }
                    } else if let Some(expected) = lasso_api::fleet::decide(&q) {
                        if expected.status != d.status
                            || expected.result != d.result
                            || d.effect.is_some()
                        {
                            (503, json!({"error":"fleet_policy_unavailable"}))
                        } else if expected.status == 200
                            && matches!(
                                lasso_api::fleet::route(&q),
                                Some(Ok(lasso_api::fleet::Route::Preview
                                    | lasso_api::fleet::Route::Execute))
                            )
                        {
                            operations.fleet_handle(&mut rt, &q, &call.body, &call.actor)?
                        } else {
                            (expected.status, expected.result)
                        }
                    } else if let Some((id, action)) = lasso_api::operator::route(&q) {
                        if d.status == 200
                            && d.effect.is_none()
                            && d.result == json!({"operatorRoute":action,"id":id})
                        {
                            if matches!(action, "history" | "diff" | "drift") {
                                history.read(&rt, &q, &id, action, &call.actor)
                            } else if matches!(action, "restore-preview" | "restore-execute")
                                || (matches!(action, "read" | "cancel")
                                    && operations.owns_restore(&q, &call.actor, &id))
                            {
                                operations.restore_request(
                                    &mut rt,
                                    &q,
                                    &id,
                                    action,
                                    &call.actor,
                                    &call.body,
                                )?
                            } else {
                                if q.role == Role::Admin {
                                    doctor_auth
                                        .with_admin(&call.actor, || {
                                            let fresh_selected = action == "execute"
                                                && call.body["planId"]
                                                    .as_str()
                                                    .is_some_and(|s| s.starts_with("selected-"))
                                                && !operations.selected_replay(
                                                    &q,
                                                    &call.actor,
                                                    &call.body,
                                                );
                                            if fresh_selected
                                                && (fenced || engine.child.try_wait()?.is_some())
                                            {
                                                return Ok((
                                                    503,
                                                    json!({"error":"source_unavailable"}),
                                                ));
                                            }
                                            operations.operator_request(
                                                &mut rt,
                                                &q,
                                                &id,
                                                action,
                                                &call.actor,
                                                &call.body,
                                            )
                                        })
                                        .unwrap_or_else(|| {
                                            Ok((403, json!({"error":"permission_denied"})))
                                        })?
                                } else {
                                    operations.operator_request(
                                        &mut rt,
                                        &q,
                                        &id,
                                        action,
                                        &call.actor,
                                        &call.body,
                                    )?
                                }
                            }
                        } else {
                            (403, json!({"error":"operation_denied"}))
                        }
                    } else {
                        execute(&mut rt, d, call.key.as_deref())?
                    };
                    if let Some((owner, key)) = operations.selected_command(&q, &call.actor, &reply)
                    {
                        pending_commands.track_selected(&rt, owner, key, call.actor);
                    }
                    if let Some(event) = start_auto_event
                        && let Some(object) = reply.1.as_object_mut()
                    {
                        object.insert("auditEvent".into(), event);
                    }
                    let _ = call.reply.send(reply);
                    if shutdown_requested {
                        restart_doctors.shutdown(&mut rt, engine.epoch, &restart_auth)?;
                        doctors.shutdown(&mut rt, engine.epoch, &doctor_auth)?;
                        rt.shutdown()?;
                        if guarded {
                            drop(engine);
                            rt.retire_stopped_worker_instance(
                                session.native().context("native binding unavailable")?,
                            )?;
                        } else if custody.is_none() && native_published {
                            rt.retire_stopped_instance(
                                session.native().context("native binding unavailable")?,
                            )?;
                        }
                        return Ok(());
                    }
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
    if std::env::var_os("LASSO_SUPERVISED_HTTP").is_some() {
        ensure!(
            args.first().is_some_and(|root| root.is_absolute()),
            "supervised HTTP requires a dedicated workspace"
        );
    }
    let linked_inspection = args
        .first()
        .is_some_and(|p| p == "--inspect-workflow-commands");
    if linked_inspection || args.first().is_some_and(|p| p == "--inspect-journals") {
        ensure!(
            args.len() == 2 && args[1].is_absolute(),
            "expected inspection profile ABSOLUTE_WORKSPACE"
        );
        let generation =
            lasso_state::Workspace::inspect_committed(&args[1], |snapshot| -> Result<u64> {
                ensure!(
                    !snapshot.documents.contains_key("restart-doctor-v1")
                        && snapshot
                            .documents
                            .get("lifecycle-v1")
                            .is_none_or(|v| v.get("restart_doctor_epoch").is_none()),
                    "restart Doctor inspection profile unavailable"
                );
                operations::Operations::inspect_settled(
                    snapshot.documents.get("operator-operations-v1").cloned(),
                )?;
                let directory = args[1].join(".service-lasso/native-state/workflows");
                if linked_inspection {
                    lasso_api::scheduled::Scheduled::inspect_settled(&directory, snapshot)
                        .map_err(|_| anyhow::anyhow!("workflow journal refused"))?;
                } else {
                    lasso_workflows::automation::Engine::inspect_settled(&directory)
                        .map_err(|_| anyhow::anyhow!("workflow journal refused"))?;
                }
                Ok(snapshot.generation)
            })
            .map_err(|_| anyhow::anyhow!("workspace journal refused"))?
            .map_err(|_| anyhow::anyhow!("workspace journal refused"))?;
        println!(
            "{}",
            json!({"scope":if linked_inspection { "operator-workflow-command-v2" } else { "operator-workflow-v1" },"generation":generation,"selectionAuthorized":false})
        );
        return Ok(());
    }
    if setup_http::command(&args).await? {
        return Ok(());
    }
    let broker_profile = match std::env::var("LASSO_BROKER_WORKSPACE") {
        Ok(v) if v == "1" => true,
        Err(std::env::VarError::NotPresent) => false,
        _ => anyhow::bail!("invalid Broker workspace profile"),
    };
    if args.first().is_some_and(|p| p == "--prepare-editor") {
        ensure!(
            args.len() == 4,
            "expected --prepare-editor SOURCE NEW_CATALOG FRESH_WORKSPACE"
        );
        lasso_native::runtime::prepare_catalog(&args[1], &args[2], &args[3])?;
        println!("{}", json!({"prepared":true}));
        return Ok(());
    }
    let mut args = args;
    let validate_only = args.last().is_some_and(|p| p == "--validate-launch");
    if validate_only {
        args.pop();
    }
    let (args, startup) = gateway_startup::Startup::parse(args)?;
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
    let ingress = ingress::Viewer::configured()?.map(std::sync::Arc::new);
    let challenge = ingress.as_ref().map(|v| v.challenge.clone());
    let writable = match std::env::var("LASSO_WRITABLE_CATALOG") {
        Ok(v) if v == "1" => true,
        Ok(_) => anyhow::bail!("invalid writable catalog opt-in"),
        Err(std::env::VarError::NotPresent) => false,
        Err(e) => return Err(e.into()),
    };
    let mut continuation = None;
    let mut supervised = None;
    if let Some(mode) = std::env::var_os("LASSO_SUPERVISED_HTTP") {
        ensure!(
            !validate_only
                && !stdio_enabled
                && !writable
                && args.len() == 4
                && [
                    "LASSO_NATIVE_BINDING_PIPE",
                    "LASSO_NATIVE_COMMAND_NONCE",
                    "LASSO_NATIVE_COMMAND_PARENT",
                    "LASSO_OWNED_BROKER_CATALOG",
                    "LASSO_OWNED_BROKER_CACHE"
                ]
                .iter()
                .all(|k| std::env::var_os(k).is_none())
                && (mode == "start-v1" || mode == "resume-v1"),
            "invalid supervised HTTP profile"
        );
        let mut key = [0u8; 32];
        std::io::Read::read_exact(&mut std::io::stdin().lock(), &mut key)?;
        ensure!(key != [0; 32], "invalid owner material");
        if mode == "resume-v1" {
            let mut old = [0u8; 32];
            std::io::Read::read_exact(&mut std::io::stdin().lock(), &mut old)?;
            ensure!(old != [0; 32] && old != key, "invalid owner rotation");
            continuation = Some(lasso_state::HttpContinuation::verify(
                &args[0], &args[1], &old, &admin,
            )?);
        }
        supervised = Some(key);
    }
    if validate_only {
        return Ok(());
    }
    if supervised.is_some() && broker_profile && continuation.is_none() {
        let inspection = lasso_state::inspect_generated_broker_workspace(&args[0])?;
        ensure!(
            matches!(
                inspection.broker_setup_state()?,
                lasso_state::BrokerSetupState::Initialized
            ),
            "supervised Broker must be initialized"
        );
    }
    let listener = startup.bind().await?;
    let host = listener.local_addr()?.to_string();
    let (sender, rx) = mpsc::sync_channel(16);
    let (shutdown, stop) = mpsc::channel();
    gateway_startup::signals(shutdown.clone())?;
    let stop_owner = shutdown.clone();
    if let Some(profile) = profile {
        let input_sender = sender.clone();
        thread::spawn(move || {
            let _ = profile.serve(input_sender);
            let _ = shutdown.send(());
        });
    } else {
        gateway_startup::stdin_eof(shutdown);
    }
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
    let origin = host.clone();
    let mut session = observability_source::Session::new(format!("http://{host}"))?;
    let native: native_proof::Slot = std::sync::Arc::new(std::sync::Mutex::new(None));
    let native_owner = native.clone();
    let doctor_auth = doctor_operations::Authorization {
        admin,
        sessions: sessions.clone(),
    };
    let mut worker = tokio::task::spawn_blocking(move || {
        let custody = match (
            std::env::var("LASSO_NATIVE_COMMAND_NONCE"),
            std::env::var("LASSO_NATIVE_COMMAND_PARENT"),
        ) {
            (Err(std::env::VarError::NotPresent), Err(std::env::VarError::NotPresent)) => None,
            (Ok(nonce), Ok(parent)) => Some(lasso_state::CommandCustody::receive(
                &args[0],
                &nonce,
                parent.parse()?,
            )?),
            _ => anyhow::bail!("incomplete native command custody"),
        };
        let admit = |rt: &Runtime| {
            if supervised.is_some() && broker_profile {
                ensure!(
                    matches!(
                        rt.broker_setup_state()?,
                        lasso_state::BrokerSetupState::Initialized
                    ),
                    "supervised Broker must be initialized"
                );
            }
            operations::Operations::load(rt)?;
            lasso_api::scheduled::Scheduled::open(rt)
        };
        let (mut rt, scheduled) = if broker_profile {
            ensure!(
                custody.is_none(),
                "unsupported Broker profile with command custody"
            );
            ensure!(
                !writable && args.len() == 4,
                "unsupported Broker profile combination"
            );
            let target = std::env::var("LASSO_BROKER_STATUS_TARGET").ok();
            let token = std::env::var("LASSO_BROKER_STATUS_TOKEN").ok();
            let probe =
                target
                    .zip(token)
                    .map(|(target, token)| lasso_native::runtime::BrokerProbe {
                        target,
                        token,
                        status: setup_http::probe,
                    });
            if let Some(proof) = continuation.as_ref() {
                Runtime::open_broker_continuation_checked(
                    &args[0], &args[1], &args[2], probe, proof, admit,
                )?
            } else {
                Runtime::open_broker_checked(&args[0], &args[1], &args[2], probe, admit)?
            }
        } else if let Some(proof) = continuation.as_ref() {
            Runtime::open_continuation_checked(&args[0], &args[1], &args[2], proof, admit)?
        } else if let Some(custody) = &custody {
            Runtime::open_custody_checked(&args[0], &args[1], &args[2], writable, custody, admit)?
        } else {
            Runtime::open_checked(&args[0], &args[1], &args[2], writable, admit)?
        };
        if broker_profile && supervised.is_some() && continuation.is_none() {
            rt.prepare_supervised_broker_checkpoint()?;
        }
        let fresh_broker = broker_profile
            && matches!(
                rt.broker_setup_state()?,
                lasso_state::BrokerSetupState::Fresh
            );
        let instance = if fresh_broker {
            None
        } else {
            let record = if let Some(key) = supervised {
                let record = rt.publish_supervised_instance(
                    &key,
                    &admin,
                    &format!("http://{origin}"),
                    continuation.as_ref(),
                )?;
                session.supervised_id(&record)?;
                record
            } else {
                rt.publish_instance(session.id(), &format!("http://{origin}"))?
            };
            if broker_profile {
                rt.bind_broker_instance(&record)?;
            }
            session.bind(record.clone())?;
            if std::env::var_os("LASSO_NATIVE_BINDING_PIPE").is_some_and(|v| v == "1") {
                println!(
                    "{}",
                    json!({"event":"native-binding","pid":std::process::id(),"binding":record})
                );
            }
            *native_owner
                .lock()
                .map_err(|_| anyhow::anyhow!("native instance publication unavailable"))? =
                Some(record.clone());
            Some(record)
        };
        let guarded = if supervised.is_some() {
            instance.as_ref()
        } else {
            None
        };
        let (channel, engine, path) = if let Some(config) = args.get(4) {
            let (channel, engine, path) =
                updates::Channel::open(config, &args[0], &args[1], &args[3], &mut rt, guarded)?;
            (Some(channel), engine, path)
        } else {
            (
                None,
                Engine::launch(&args[3], 1, &mut rt, guarded)?,
                args[3].clone(),
            )
        };
        if continuation.is_some() {
            rt.finish_supervised_reconciliation(
                instance
                    .as_ref()
                    .context("supervised binding unavailable")?,
            )?;
        }
        let operations = operations::Operations::open(&mut rt)?;
        let mut trust = lasso_api::trust::TrustState::default();
        let services: Vec<_> = rt.inventory.services.values().cloned().collect();
        if startup.auto_approve {
            trust.auto_approve_pending(&services, "startup-auto-approve");
        }
        if startup.autostart && trust.blocked_services(&services).is_empty() {
            rt.apply_startup()?;
        }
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
                custody: custody.as_ref(),
                guarded: guarded.is_some(),
                native_published: instance.is_some(),
                operations,
                scheduled,
                doctor_auth,
                observer,
                trust,
            },
        )
    });
    let app = Router::new()
        .fallback(handler)
        .layer(axum::middleware::from_fn(audit_no_store))
        .layer(axum::extract::DefaultBodyLimit::max(65536))
        .with_state(App {
            native,
            http_mcp: http_mcp::Mode::configured(),
            broker_profile,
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
    let (drain, drained) = oneshot::channel();
    let serving = axum::serve(capacity::Bounded::new(listener), app)
        .with_graceful_shutdown(async {
            let _ = drained.await;
        })
        .into_future();
    tokio::pin!(serving);
    tokio::select! {
        value=&mut worker => {
            let result=value?;
            let _=drain.send(());
            tokio::time::timeout(Duration::from_secs(5),&mut serving).await??;
            result
        },
        result=&mut serving => {
            let _=stop_owner.send(());
            let owner=worker.await?;
            result?;
            owner
        }
    }
}

#[cfg(test)]
mod editor_projection_tests {
    use super::*;
    #[test]
    fn malformed_doctor_requests_never_serialize_original_private_fields() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        let catalog = root.path().join("catalog");
        std::fs::create_dir_all(catalog.join("svc")).unwrap();
        std::fs::write(
            catalog.join("svc/service.json"),
            json!({"id":"svc","name":"Fixture"}).to_string(),
        )
        .unwrap();
        let custodian = root.path().join("custodian");
        std::fs::write(&custodian, b"never launched").unwrap();
        let mut runtime = Runtime::open(&workspace, &catalog, &custodian).unwrap();
        for (method, target) in [
            ("PUT", "/api/operator/v2/services/svc/preview"),
            ("POST", "/api/operator/v2/services/svc/preview?bad=true"),
            ("POST", "/api/operator/v2/unknown"),
        ] {
            let (reply, _) = oneshot::channel();
            let call = Call {
                stdio: false,
                method: method.into(),
                target: target.into(),
                body: json!({"actionId":lasso_api::doctor::ACTION,"confirmationResponse":"private-doctor-material","command":"private-doctor-material"}),
                role: Role::Admin,
                key: None,
                actor: [1; 32],
                reply,
            };
            let query = query(&mut runtime, 1, &call, "private-context").unwrap();
            assert_eq!(
                query.body,
                json!({"doctorRequest":{"kind":"invalid","valid":false}})
            );
            assert!(
                !serde_json::to_string(&query)
                    .unwrap()
                    .contains("private-doctor-material")
            );
            assert_eq!(query.decide().unwrap().status, 400);
        }
        runtime.shutdown().unwrap();
    }
    #[test]
    fn current_log_selector_never_crosses_policy_boundary() {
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
        let custodian = root.path().join("custodian");
        std::fs::write(&custodian, b"fixture").unwrap();
        let mut rt = Runtime::open(&workspace, &catalog, &custodian).unwrap();
        let (reply, _) = oneshot::channel();
        let call = Call {
            stdio: false,
            role: Role::Admin,
            method: "GET".into(),
            target: "/api/logs/search?service=demo&q=private-selector".into(),
            body: json!({"private":"body"}),
            key: None,
            actor: [0; 32],
            reply,
        };
        let q = query(&mut rt, 1, &call, "binding").unwrap();
        assert_eq!(q.target, "/api/logs/search");
        assert!(q.services.is_empty() && q.audit.is_empty() && q.body.is_null());
        let frame = serde_json::to_string(&q).unwrap();
        assert!(
            !frame.contains("private-selector")
                && !frame.contains("demo")
                && !frame.contains("\"private\"")
        );
        rt.shutdown().unwrap();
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
