#[path = "../browser.rs"]
mod browser;
#[path = "../capacity.rs"]
mod capacity;
#[path = "../certificate_inventory.rs"]
mod certificate_inventory;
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
#[path = "../inbox_pages.rs"]
mod inbox_pages;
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
#[cfg(target_os = "linux")]
#[path = "../operator_host.rs"]
mod operator_host;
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
#[path = "../current_log_http.rs"]
mod current_log_http;
#[path = "../diagnostics_bundle.rs"]
mod diagnostics_bundle;
#[path = "../direct_http.rs"]
mod direct_http;
use lasso_api::{Decision, Query, Role};
use lasso_native::runtime::{ReadinessTurn, Request, Runtime};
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
        let artifact = lasso_state::ArtifactGuard::from_env()?;
        let expected_artifact = artifact.as_ref().map(|guard| guard.tag()).transpose()?;
        let mut command = Command::new(path);
        command.env_clear();
        if let Some(value) = std::env::var_os(lasso_state::ARTIFACT_CUSTODY_ENV) {
            command.env(lasso_state::ARTIFACT_CUSTODY_ENV, value);
        }
        command
            .arg(epoch.to_string())
            .env(wire::NEGOTIATE, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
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
        let mut ready = ready;
        let observed_artifact = ready
            .as_object_mut()
            .and_then(|value| value.remove("artifactCustody"));
        ensure!(
            observed_artifact == expected_artifact.map(V::String),
            "policy artifact custody mismatch"
        );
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
    fn exchange(&mut self, q: &Query, frame: Vec<u8>) -> Result<Decision> {
        self.exchange_within(q, frame, Duration::from_secs(3))
    }
    fn exchange_within(
        &mut self,
        q: &Query,
        mut frame: Vec<u8>,
        timeout: Duration,
    ) -> Result<Decision> {
        ensure!(frame.len() < self.limit(), "policy frame exceeds limit");
        frame.push(b'\n');
        self.tx
            .try_send(frame)
            .map_err(|_| anyhow::anyhow!("worker channel closed"))?;
        let d: Decision = serde_json::from_slice(&self.rx.recv_timeout(timeout)?)?;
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
type RegistrationSource = fn(
    &lasso_native::runtime::registration::Selection,
) -> lasso_native::runtime::RegistrationResult;
type CatalogData = (
    Vec<lasso_native::packages::Entry>,
    Option<lasso_native::packages::Resolved>,
);
type CatalogSource = fn(&str) -> Result<CatalogData>;
pub fn live_catalog(id: &str) -> Result<CatalogData> {
    let entries = lasso_native::packages::index()?;
    let package = if id.is_empty() {
        None
    } else {
        Some(
            entries
                .iter()
                .find(|e| e.package == id)
                .context("package unavailable")?
                .resolve()?,
        )
    };
    Ok((entries, package))
}
struct LoginProfile {
    acknowledged: Option<bool>,
}
impl LoginProfile {
    fn auth(&self, role: Role) -> V {
        let mut auth = lasso_api::discovery::security(role)["auth"].take();
        // The sign-in contract exposes an identity, not a grant list.
        auth["actor"]
            .as_object_mut()
            .unwrap()
            .retain(|key, _| matches!(key.as_str(), "actorId" | "kind" | "authenticated"));
        // This is the request-specific loopback decision. No remote login admission.
        auth["policy"]["remoteAuthRequired"] = json!(false);
        if let Some(ack) = self.acknowledged {
            auth["policy"]["localOperatorConfigured"] = json!(true);
            auth["policy"]["firstRunPending"] = json!(!ack);
            auth["policy"]["credentialsAcknowledged"] = json!(ack);
        }
        auth
    }
}
enum Work {
    Request(Box<Call>),
    Login {
        accepted: bool,
        reply: oneshot::Sender<Option<LoginProfile>>,
    },
}
struct Call {
    terminal: Option<lasso_api::terminal_http::Keys>,
    browser: bool,
    stdio: bool,
    catalog: Option<CatalogData>,
    manifest: Option<Vec<u8>>,
    inventory: Option<Vec<lasso_broker::Metadata>>,
    method: String,
    target: String,
    body: V,
    role: Role,
    key: Option<String>,
    actor: [u8; 32],
    reply: oneshot::Sender<(u16, V)>,
}
struct PublicActors {
    sessions: std::sync::Arc<browser::Sessions>,
    admin: [u8; 32],
    observer: [u8; 32],
}
impl PublicActors {
    fn binding(&self, workspace: &str, role: Role, actor: &[u8; 32]) -> String {
        let direct = if role == Role::Admin {
            &self.admin
        } else {
            &self.observer
        };
        // Preserve existing direct-token receipts. Browser sessions get a separate namespace.
        if bool::from(direct.ct_eq(actor)) {
            format!("slrc_{:x}", Sha256::digest(format!("{workspace}:{role:?}")))
        } else {
            format!(
                "slrc_{:x}",
                Sha256::digest(
                    [format!("{workspace}:{role:?}:browser:").as_bytes(), actor].concat()
                )
            )
        }
    }
    fn current(&self, workspace: &str, q: &Query) -> bool {
        let direct = if q.role == Role::Admin {
            &self.admin
        } else {
            &self.observer
        };
        matches!(q.role, Role::Admin | Role::Observer)
            && (q.binding == self.binding(workspace, q.role, direct)
                || self.sessions.any_active(q.role, |actor| {
                    q.binding == self.binding(workspace, q.role, actor)
                }))
    }
}
struct OwnerIdentity<'a> {
    custody: Option<&'a lasso_state::CommandCustody>,
    doctor_auth: doctor_operations::Authorization,
    metadata_profiles: Vec<Role>,
    http_mode: http_mcp::Mode,
    public: PublicActors,
    operations: operations::Operations,
    scheduled: lasso_api::scheduled::Scheduled,
    #[cfg(target_os = "linux")]
    managed: Option<operator_host::Host>,
    binding: String,
    session: observability_source::Session,
}
#[derive(Clone)]
struct App {
    http_mcp: http_mcp::Mode,
    catalog_source: CatalogSource,
    registration_source: RegistrationSource,
    fetch_slots: std::sync::Arc<tokio::sync::Semaphore>,
    #[cfg(target_os = "linux")]
    managed: bool,
    broker_profile: bool,
    native: native_proof::Slot,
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
async fn operator_no_store(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let operator = request.uri().path().starts_with("/api/operator/v2/")
        || matches!(
            request.uri().path(),
            "/api/mcp/info" | "/api/audit" | "/api/runtime/settings/startup"
        );
    let terminal = lasso_api::terminal_http::claimed(&request.uri().to_string());
    let mut response = next.run(request).await;
    if terminal {
        response = lasso_api::terminal_http::normalize(response).await;
    }
    if operator {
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
    #[cfg(target_os = "linux")]
    if app.managed
        && (uri.path().starts_with("/api/runtime/auth/") || uri.path().starts_with("/api/setup/"))
    {
        if !operator_host::direct(&headers) || uri.query().is_some() {
            return error(403, "direct_loopback_required");
        }
        if let Some(op) = match (method.as_str(), uri.path()) {
            ("GET", "/api/runtime/auth/first-run") => Some("reveal"),
            ("POST", "/api/runtime/auth/first-run/acknowledge") => Some("ack"),
            ("POST", "/api/setup/bootstrap") => Some("/api/setup/bootstrap"),
            _ => None,
        } {
            if standard.is_some() || local.is_some() {
                return error(401, "ambiguous_identity");
            }
            if method == Method::POST
                && headers
                    .get("content-type")
                    .and_then(|s| s.to_str().ok())
                    .and_then(|s| s.split(';').next())
                    != Some("application/json")
            {
                return error(415, "expected_json");
            }
            if (method == Method::GET && !bytes.is_empty())
                || (method == Method::POST
                    && lasso_state::decode_bounded_json(&bytes).ok() != Some(json!({})))
            {
                return error(400, "invalid_request");
            }
            return operator_host::dispatch(&app, op, json!({}), Role::Anonymous).await;
        }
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
        #[cfg(target_os = "linux")]
        if app.managed && body["method"] == "token" && body.as_object().is_none_or(|o| o.len() != 2)
        {
            return error(400, "invalid_request");
        }
        #[cfg(target_os = "linux")]
        if app.managed && body["method"] == "password" {
            if operator_host::password_form(&body).is_none() {
                return error(400, "invalid_request");
            }
            return operator_host::dispatch(&app, "login", body, Role::Anonymous).await;
        }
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
            #[cfg(target_os = "linux")]
            if app.managed {
                return operator_host::dispatch(&app, "login", body, Role::Anonymous).await;
            }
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
        {
            return error(503, "login_audit_unavailable");
        }
        let Ok(Some(profile)) = rx.await else {
            return error(503, "login_audit_unavailable");
        };
        let Some(role) = role else {
            return error(401, "local_auth_rejected");
        };
        let Some(token) = app.sessions.issue(role) else {
            return error(503, "session_limit");
        };
        let mut response =
            Json(json!({"auth":profile.auth(role),"session":{"kind":"local-token","token":token}}))
                .into_response();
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
    #[cfg(target_os = "linux")]
    if app.managed && session_role.is_some() {
        let result = operator_host::dispatch(&app, "validate", V::Null, Role::Anonymous).await;
        if result.status() != StatusCode::OK {
            app.sessions.revoke(&token);
            return error(401, "session_unavailable");
        }
    }
    if uri.path() == "/api/mcp"
        && let Some(reply) = app.http_mcp.early(&method)
    {
        return reply;
    }
    if uri.path() == "/api/mcp/info" && method == Method::GET {
        if let Some(reply) = app.http_mcp.unavailable() {
            return reply;
        }
        if !bytes.is_empty() {
            return error(400, "invalid_request");
        }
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
        return error(401, "authentication_required");
    }
    let terminal_keys = if lasso_api::terminal_http::claimed(&uri.to_string()) {
        match lasso_api::terminal_http::transport(
            method.as_str(),
            &uri.to_string(),
            &headers,
            bytes.len(),
        ) {
            Ok(keys) => Some(keys),
            Err(code) => {
                return error(
                    if code == "permission_denied" {
                        403
                    } else {
                        400
                    },
                    code,
                );
            }
        }
    } else {
        None
    };
    let body = if bytes.is_empty() {
        V::Null
    } else {
        if !(method == Method::POST
            || (method == Method::PUT
                && lasso_api::service_config::route(method.as_str(), &uri.to_string()).is_some())
            || (method == Method::PATCH
                && (uri.path().ends_with("/meta") || lasso_api::inbox_http::target(uri.path()))))
            || (terminal_keys.is_none()
                && headers
                    .get("content-type")
                    .and_then(|s| s.to_str().ok())
                    .and_then(|s| s.split(';').next())
                    != Some("application/json"))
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
    let mut inventory = None;
    let mut catalog = None;
    let mut manifest = None;
    let result = loop {
        let resolved = inventory.is_some() || manifest.is_some() || catalog.is_some();
        let (reply, rx) = oneshot::channel();
        if app
            .sender
            .try_send(Work::Request(Box::new(Call {
                terminal: terminal_keys.clone(),
                catalog: catalog.take(),
                manifest: manifest.take(),
                browser: viewer.is_none() && session_role.is_some(),
                stdio: false,
                inventory: inventory.take(),
                role,
                method: method.to_string(),
                target: if setup {
                    uri.path().into()
                } else {
                    uri.to_string()
                },
                body: if setup { V::Null } else { body.clone() },
                actor: viewer.unwrap_or(token),
                key: key.clone(),
                reply,
            })))
            .is_err()
        {
            return error(503, "busy");
        }
        let result = rx.await;
        if let Ok((101, ref request)) = result {
            let Some(id) = request.as_str() else {
                return error(503, "invalid_resolution");
            };
            if resolved
                || !(uri.path() == "/api/operator/v2/catalog"
                    && id.is_empty()
                    && method == Method::GET
                    || uri.path().starts_with("/api/operator/v2/catalog/")
                        && !id.is_empty()
                        && role == Role::Admin)
            {
                return error(503, "invalid_resolution");
            }
            let Ok(slot) = app.fetch_slots.clone().try_acquire_owned() else {
                return error(503, "busy");
            };
            let source = app.catalog_source;
            let id = id.to_owned();
            let Ok(Ok(data)) = tokio::task::spawn_blocking(move || {
                let _permit = slot;
                source(&id)
            })
            .await
            else {
                return error(503, "source_unavailable");
            };
            catalog = Some(data);
            continue;
        }
        if let Ok((100, ref request)) = result {
            if resolved
                || role != Role::Admin
                || method != Method::POST
                || !matches!(
                    uri.path(),
                    "/api/operator/v2/register/preview" | "/api/operator/v2/register/execute"
                )
            {
                return error(503, "invalid_resolution");
            }
            let Ok(selection) = serde_json::from_value::<
                lasso_native::runtime::registration::Selection,
            >(request.clone()) else {
                return error(503, "invalid_resolution");
            };
            if !selection.approved() {
                return error(403, "unapproved_release");
            }
            let Ok(slot) = app.fetch_slots.clone().try_acquire_owned() else {
                return error(503, "busy");
            };
            let source = app.registration_source;
            let Ok(Ok(bytes)) = tokio::task::spawn_blocking(move || {
                let _permit = slot;
                source(&selection)
            })
            .await
            else {
                return error(503, "release_provenance_unavailable");
            };
            manifest = Some(bytes);
            continue;
        }

        if let Ok((102, ref value)) = result {
            if resolved
                || role != Role::Admin
                || method != Method::GET
                || uri.path() != "/api/operator/v2/secrets-broker"
                || value != &json!({"brokerInventory":true})
            {
                return error(503, "broker_unavailable");
            }
            let Some(broker) = &app.broker else {
                return error(503, "broker_unavailable");
            };
            let Some(rows) = broker.inventory().await else {
                return error(503, "broker_unavailable");
            };
            inventory = Some(rows);
            continue;
        }
        break result;
    };
    if setup {
        let mut response = match result {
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
    let mut response = match result {
        Ok((200, value))
            if method == Method::GET
                && lasso_api::event_page::allowed(role)
                && lasso_api::event_page::route(&uri.to_string())
                && value == json!({"managementRead":"events"}) =>
        {
            let revoked = || session_role.is_some() && app.sessions.role(&token) != session_role;
            if revoked() {
                return error(401, "authentication_required");
            }
            let Some(page) = lasso_api::event_page::parse(&uri.to_string()) else {
                return error(400, "invalid_request");
            };
            let response = match &app.broker {
                Some(b) => b.events(&page).await,
                None => error(503, "broker_unavailable"),
            };
            if revoked() {
                return error(401, "authentication_required");
            }
            response
        }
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
            if uri.path().starts_with("/api/operator/v2/") {
                response
                    .headers_mut()
                    .insert("cache-control", "no-store".parse().unwrap());
            }
            response
        }
        Err(_) => error(503, "unavailable"),
    };
    if uri.path().starts_with("/api/operator/v2/") || uri.path() == lasso_api::BUNDLE {
        response
            .headers_mut()
            .insert("cache-control", "no-store".parse().unwrap());
    }
    response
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

fn request_nonce() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("entropy"))?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}
fn public_health(call: &Call) -> bool {
    !call.browser
        && !call.stdio
        && call.key.is_none()
        && call.method == "GET"
        && call.target == "/api/health"
        && call.body.is_null()
        && matches!(call.role, Role::Anonymous | Role::Admin | Role::Observer)
}
fn health_query(
    epoch: u64,
    revision: u64,
    digest: &str,
    call: &Call,
    binding: &str,
) -> Result<Query> {
    ensure!(public_health(call), "unexpected health request");
    Ok(Query {
        epoch,
        revision,
        request_id: request_nonce()?,
        role: call.role,
        method: call.method.clone(),
        target: call.target.clone(),
        body: V::Null,
        services: vec![],
        audit: vec![],
        digest: digest.into(),
        binding: format!(
            "slrc_{:x}",
            Sha256::digest(format!("{binding}:{:?}", call.role))
        ),
    })
}
fn query(rt: &mut Runtime, epoch: u64, call: &Call, binding: &str) -> Result<Query> {
    if public_health(call) {
        return health_query(epoch, rt.revision(), &rt.inventory.digest, call, binding);
    }
    let request_id = request_nonce()?;
    if lasso_api::terminal_http::claimed(&call.target) {
        let selected = lasso_api::terminal_http::select(&call.method, &call.target)
            .map_err(|_| anyhow::anyhow!("invalid terminal route"))?;
        return Ok(Query {
            epoch,
            revision: rt.revision(),
            request_id,
            role: call.role,
            method: call.method.clone(),
            target: lasso_api::terminal_http::policy_target(selected.kind).into(),
            body: V::Null,
            services: vec![],
            audit: vec![],
            digest: rt.inventory.digest.clone(),
            binding: binding.into(),
        });
    }
    let mut services = Vec::new();
    let log_endpoint = lasso_api::current_logs::endpoint(&call.target).or_else(|| {
        (call.target.split('?').next() == Some(lasso_api::BUNDLE)).then_some(lasso_api::BUNDLE)
    });
    if call.method == "GET"
        && call.target.split('?').next() == Some("/api/operator/v2/health-check-samples")
    {
        // Reading history cannot trigger the list projection or a fresh probe.
    } else if log_endpoint.is_some()
        || lasso_api::operator_audit::claimed(&call.target)
        || lasso_api::inbox_alias::claimed(&call.target)
    {
        // Only authorize the route here. Select private capture after the reply.
    } else if (call.method == "GET" && call.target.split('?').next() == Some("/api/health"))
        || lasso_api::runtime_control::route(&call.method, &call.target)
    {
        // Health challenges depend only on the selected worker and generation.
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
            let mut requirements = json!([]);
            let dependencies = if call.role == Role::McpReader {
                // Preserve an unresolved graph as unavailable for the worker.
                // It must not terminate the supervisor or expose resolver errors.
                match rt.inventory.graph.resolved_dependencies(id) {
                    Ok((ids, mut bindings)) => {
                        for binding in &mut bindings {
                            for field in ["capability", "requirement", "version"] {
                                binding[field] = V::String(display(&binding[field], ""));
                            }
                        }
                        requirements = V::Array(bindings);
                        json!(ids)
                    }
                    Err(_) => {
                        requirements = V::Null;
                        json!([])
                    }
                }
            } else if diagnostic
                || call.target.split('?').next().is_some_and(|path| {
                    path == "/api/dependencies" || path.starts_with("/api/dependencies/")
                })
            {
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
            services.push(json!({"id":id,"name":display(&m["name"],id),"description":display(&m["description"],""),"enabled":m["enabled"]!=false,"dependencies":dependencies,"source":"manifest","status":"discovered","role":if m["role"]=="provider"{"provider"}else{"service"},"version":m["version"].as_str().map(|_|display(&m["version"],"")),"ports":if diagnostic && profile.is_none(){serde_json::Map::new()}else{m["ports"].as_object().cloned().unwrap_or_default()},"providerRequirements":requirements,"lifecycle":status}));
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
                services.last_mut().unwrap()["customIsolation"] =
                    lasso_native::isolation::status(&m["isolation"])
                        .map(|_| m["isolation"].clone())
                        .unwrap_or(V::Null);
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
        target: log_endpoint.unwrap_or(&call.target).to_owned(),
        body: if log_endpoint.is_some() || lasso_api::direct::claimed(&call.target) {
            V::Null
        } else if lasso_api::restart_doctor::claimed(rt, &call.target, &call.body) {
            json!({"restartDoctorRequest":lasso_api::restart_doctor::request_shape(&call.method,&call.target,&call.body)})
        } else if lasso_api::doctor::claimed(&call.target, &call.body) {
            json!({"doctorRequest":lasso_api::doctor::request_shape(&call.method,&call.target,&call.body)})
        } else if call.target.starts_with("/api/operator/v2/services/")
            && call.body["actionId"] == "service_remove_retain_data"
        {
            json!({"actionId":"service_remove_retain_data"})
        } else if lasso_api::service_meta::operator_target(&call.target).is_some()
            || lasso_api::operator_audit::claimed(&call.target)
            || lasso_api::inbox_alias::claimed(&call.target)
            || lasso_api::inbox_http::target(&call.target)
        {
            V::Null
        } else if lasso_api::queue_http::private(&call.target, &call.body) {
            json!({"queueExecution":true})
        } else if lasso_api::service_config::route(&call.method, &call.target).is_some()
            || call
                .target
                .split('?')
                .next()
                .is_some_and(|p| p.ends_with("/config-preview"))
            || call.target.contains("/config/backups/")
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

fn execute(
    rt: &mut Runtime,
    d: Decision,
    key: Option<&str>,
    turn: &mut dyn FnMut(ReadinessTurn<'_>) -> Result<()>,
) -> Result<(u16, V)> {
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
        rt.dispatch_interactive(request, Some(key), turn)
    } else {
        let outcome = rt.dispatch_interactive(request, None, turn);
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
fn capture_doctor_sources(
    rt: &Runtime,
    q: &mut Query,
    fleet_pages: &mut lasso_api::fleet::Pages,
    call: &Call,
    pending: bool,
) {
    if let Some((id, kind)) = lasso_api::doctor::select(&call.method, &call.target, &call.body) {
        q.body["doctorSource"] = lasso_api::doctor::capture(rt, q, &id, kind);
        if kind == lasso_api::doctor::Kind::Preview
            && (pending
                || rt
                    .inventory
                    .services
                    .keys()
                    .any(|id| rt.command_occupies_service(id)))
        {
            q.body["doctorSource"]["available"] = json!(false);
            q.body["doctorSource"]["commitment"] = V::Null;
        }
    }
    if lasso_api::fleet::route(q).is_some() {
        q.body = json!({"fleetSource":lasso_api::fleet::capture(rt,q,fleet_pages,&call.actor),"requestShape":lasso_api::fleet::request_shape(&call.body,matches!(lasso_api::fleet::route(q),Some(Ok(lasso_api::fleet::Route::Execute))))});
        if (pending
            || rt
                .inventory
                .services
                .keys()
                .any(|id| rt.command_occupies_service(id)))
            && q.body["fleetSource"]["recovery"].is_object()
        {
            q.body["fleetSource"]["recovery"]["doctor"]["availability"] =
                json!({"supported":true,"available":false,"reasonCode":"source_unavailable"});
            q.body["fleetSource"]["recovery"]["doctor"]["expectedRevision"] = V::Null;
        }
    }
}
fn actor(
    mut rt: Runtime,
    mut path: PathBuf,
    mut engine: Engine,
    mut channel: Option<updates::Channel>,
    rx: mpsc::Receiver<Work>,
    identity: OwnerIdentity<'_>,
) -> Result<()> {
    let OwnerIdentity {
        public,
        doctor_auth,
        binding,
        session,
        custody,
        mut operations,
        mut scheduled,
        metadata_profiles,
        http_mode,
        #[cfg(target_os = "linux")]
        mut managed,
    } = identity;
    let mut next = Instant::now();
    let mut doctors = doctor_operations::Doctors::default();
    let mut restart_doctors = restart_doctor_operations::Restarts::default();
    let restart_auth = restart_doctor_operations::Authorization {
        admin: doctor_auth.admin,
        sessions: doctor_auth.sessions.clone(),
    };
    let mut managed_updates = lasso_api::managed_update_http::Managed::default();
    let mut fleet_pages = lasso_api::fleet::Pages::default();
    let mut audit_pages = lasso_api::operator_audit::Pages::new()?;
    let mut inbox_pages = inbox_pages::Pages::new()?;
    let mut history = history_reads::Pages::default();
    #[cfg(target_os = "linux")]
    let mut terminals = lasso_api::terminal_http::owner::Owner::new(&rt, session.id().to_owned())
        .map_err(|_| anyhow::anyhow!("terminal owner unavailable"))?;
    let schedule_binding = lasso_api::scheduled::owner_binding(&binding);
    let schedule_current = |id: &str| {
        id == schedule_binding
            || public.sessions.any_active(Role::Admin, |actor| {
                public.binding(&binding, Role::Admin, actor) == id
            })
    };
    let mut retire_at = Instant::now() + Duration::from_secs(60);
    let mut fenced = false;
    let mut pending_commands = command_owner::Pending::default();
    let mut interrupted_read = None;
    let mut deferred = None;
    let mut restarts = std::collections::VecDeque::new();
    let mut epoch = engine.epoch;
    let mut retry_at = Instant::now();
    loop {
        if let Some(custody) = &custody
            && let Err(error) = custody.verify()
        {
            doctors.shutdown(&mut rt, engine.epoch, &doctor_auth)?;
            operations.shutdown_selected(&mut rt)?;
            return Err(error.into());
        }
        if rt.owner_stopping() {
            restart_doctors.shutdown(&mut rt, engine.epoch, &restart_auth)?;
            doctors.shutdown(&mut rt, engine.epoch, &doctor_auth)?;
            operations.shutdown_selected(&mut rt)?;
            if custody.is_none() && !rt.broker_profile() {
                rt.retire_stopped_instance(
                    session.native().context("native binding unavailable")?,
                )?;
            }
            return Ok(());
        }
        pending_commands.tick(&mut rt)?;
        operations.reconcile_selected(&mut rt)?;
        let setup_actor = |actor: &[u8; 32]| {
            operations.setup_actor_matches(&public.binding(&binding, Role::Admin, actor), actor)
        };
        let still_authorized = !operations.setup_active()
            || setup_actor(&public.admin)
            || public.sessions.any_active(Role::Admin, setup_actor);
        let current = (!fenced && engine.child.try_wait()?.is_none() && still_authorized)
            .then_some(engine.epoch);
        operations.poll_setup(&mut rt, current)?;
        if Instant::now() >= next {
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
            rt.tick()?;
            if !operations.setup_active()
                && !doctors.active()
                && !restart_doctors.active()
                && !fenced
                && engine.child.try_wait()?.is_none()
            {
                operations.dispatch_due(&mut rt, engine.epoch, |q| {
                    if q.role == Role::Admin {
                        let Some((id, "execute")) = lasso_api::operator::route(q) else {
                            return false;
                        };
                        return engine.extended
                            && engine.decide(q).is_ok_and(|d| {
                                d.status == 200
                                    && d.effect.is_none()
                                    && d.result == json!({"operatorRoute":"execute","id":id})
                            })
                            && public.current(&binding, q);
                    }
                    let name = &q.body["params"]["name"];
                    engine.extended
                        && engine.decide(q).is_ok_and(|d| {
                            d.status == 200
                                && d.effect.is_none()
                                && d.result == json!({"guardedTool":name})
                        })
                })?;
                scheduled.tick(&mut rt, &schedule_current, |q| {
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
            match deferred
                .take()
                .map_or_else(|| rx.recv_timeout(Duration::from_millis(40)), Ok)
            {
                Ok(Work::Request(call)) => *call,
                Ok(Work::Login { accepted, reply }) => {
                    let profile = (!fenced).then_some(LoginProfile { acknowledged: None });
                    #[cfg(target_os = "linux")]
                    let profile = profile.and_then(|plain| match managed.as_mut() {
                        Some(host) => host.login_profile(&rt).ok(),
                        None => Some(plain),
                    });
                    let written = profile.filter(|_| rt.record_login(accepted).is_ok());
                    let _ = reply.send(written);
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => {
                    restart_doctors.shutdown(&mut rt, engine.epoch, &restart_auth)?;
                    doctors.shutdown(&mut rt, engine.epoch, &doctor_auth)?;
                    return operations.shutdown_selected(&mut rt);
                }
            }
        };
        if call.reply.is_closed() {
            continue;
        }
        if call.browser && public.sessions.role(&call.actor) != Some(call.role) {
            let _ = call.reply.send((403, json!({"error":"permission_denied"})));
            continue;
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
        if (doctors.active() || restart_doctors.active())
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
        #[cfg(target_os = "linux")]
        if let Some(host) = managed.as_mut()
            && (call.method == "@private"
                || (call.method == "GET"
                    && matches!(
                        call.target.as_str(),
                        "/api/setup/status" | "/api/security" | "/api/runtime/security"
                    )))
        {
            if fenced {
                let _ = call
                    .reply
                    .send((503, json!({"error":"operator_unavailable"})));
                continue;
            }
            let result = host
                .dispatch(&mut rt, &call)
                .unwrap_or_else(|_| (503, json!({"error":"operator_unavailable"})));
            let _ = call.reply.send(result);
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
        if call.target.split('?').next() == Some("/api/audit") {
            let reply = if call.stdio || !matches!(call.role, Role::Admin | Role::Observer) {
                (403, json!({"error":"permission_denied"}))
            } else if call.method != "GET" {
                (405, json!({"error":"method_not_allowed"}))
            } else {
                match rt.lifecycle_events() {
                    Ok(events) => (200, lasso_api::audit_http::page(events, &call.target)),
                    Err(_) => (503, json!({"error":"source_unavailable"})),
                }
            };
            let _ = call.reply.send(reply);
            continue;
        }
        if call.method == "GET" && call.target.split('?').next() == Some("/api/mcp/info") {
            let reply = if call.stdio || !matches!(call.role, Role::Admin | Role::Observer) {
                (403, json!({"error":"permission_denied"}))
            } else {
                let profiles: Vec<_> = metadata_profiles
                    .iter()
                    .copied()
                    .filter(|r| http_mode.permits(*r))
                    .collect();
                (
                    200,
                    lasso_api::http_info(&profiles, rt.inventory.services.len()),
                )
            };
            let _ = call.reply.send(reply);
            continue;
        }
        let mut q = query(&mut rt, engine.epoch, &call, &binding)?;
        if lasso_api::terminal_http::claimed(&call.target) {
            q.binding = public.binding(&binding, q.role, &call.actor);
        }
        if operations.setup_active()
            && q.method != "GET"
            && !matches!(
                lasso_api::operator::route(&q),
                Some((_, "cancel" | "execute"))
            )
        {
            let _ = call.reply.send((409, json!({"error":"operation_busy"})));
            continue;
        }
        capture_doctor_sources(
            &rt,
            &mut q,
            &mut fleet_pages,
            &call,
            operations.effects_pending(),
        );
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
        let command_route = command_owner::handles(&rt, &q);
        let coop = q.target.starts_with("/api/native/v3/workflows/");
        if !lasso_api::doctor::claimed(&call.target, &call.body)
            && !lasso_api::restart_doctor::claimed(&rt, &call.target, &call.body)
            && (command_route
                || coop
                || (call.target.starts_with("/api/operator/v2/services/")
                    && call.body["actionId"] != "service_remove_retain_data"
                    && call
                        .target
                        .split('?')
                        .next()
                        .is_some_and(|p| p.ends_with("/preview"))))
        {
            q.body = V::Null;
        }
        if lasso_api::doctor::claimed(&call.target, &call.body)
            || lasso_api::restart_doctor::claimed(&rt, &call.target, &call.body)
            || lasso_api::operator::route(&q).is_some()
            || coop
            || (!command_route && lasso_api::scheduled::route(&q))
        {
            q.binding = public.binding(&binding, q.role, &call.actor);
        }
        if lasso_api::fleet::route(&q).is_some() {
            q.binding = public.binding(&binding, q.role, &call.actor);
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
        if lasso_api::direct::claimed(&q.target)
            || q.target == lasso_api::BUNDLE
            || lasso_api::current_logs::endpoint(&q.target).is_some()
        {
            q.binding = public.binding(&binding, q.role, &call.actor);
            q.services.clear();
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
                    if call.browser && public.sessions.role(&call.actor) != Some(call.role) {
                        let _ = call.reply.send((403, json!({"error":"permission_denied"})));
                        continue;
                    }
                    if (coop || (!command_route && lasso_api::scheduled::route(&q)))
                        && q.role == Role::Admin
                        && !schedule_current(&q.binding)
                    {
                        let _ = call.reply.send((403, json!({"error":"permission_denied"})));
                        continue;
                    }
                    if lasso_api::terminal_http::claimed(&call.target) {
                        let expected = lasso_api::terminal_http::policy(&q);
                        let response = if d.effect.is_some()
                            || d.status != expected.status
                            || d.result != expected.result
                        {
                            lasso_api::terminal_http::failure(
                                &q.request_id,
                                503,
                                "source_unavailable",
                            )
                        } else if expected.status != 200 {
                            lasso_api::terminal_http::failure(
                                &q.request_id,
                                expected.status,
                                expected.result["code"]
                                    .as_str()
                                    .unwrap_or("permission_denied"),
                            )
                        } else if call.stdio
                            || call.terminal.is_none()
                            || q.role != Role::Admin
                            || !public.current(&binding, &q)
                        {
                            lasso_api::terminal_http::failure(
                                &q.request_id,
                                403,
                                "permission_denied",
                            )
                        } else {
                            #[cfg(target_os = "linux")]
                            {
                                let selected =
                                    lasso_api::terminal_http::select(&call.method, &call.target);
                                let parsed = selected.and_then(|selection| {
                                    lasso_api::terminal_http::body(selection.kind, &call.body)
                                        .map(|body| (selection, body))
                                });
                                match parsed {
                                    Err(code) => {
                                        lasso_api::terminal_http::failure(&q.request_id, 400, code)
                                    }
                                    Ok((selection, body)) => {
                                        let actor_current = |actor: &[u8; 32]| {
                                            bool::from(public.admin.ct_eq(actor))
                                                || public
                                                    .sessions
                                                    .any_active(Role::Admin, |active| {
                                                        bool::from(active.ct_eq(actor))
                                                    })
                                        };
                                        let authorize = || {
                                            !call.reply.is_closed()
                                                && actor_current(&call.actor)
                                                && (!call.browser
                                                    || public.sessions.role(&call.actor)
                                                        == Some(Role::Admin))
                                        };
                                        let authority =
                                            lasso_api::terminal_http::owner::Authority {
                                                actor: call.actor,
                                                current: &authorize,
                                                active_actor: &actor_current,
                                            };
                                        match terminals.dispatch(
                                            &mut rt,
                                            selection,
                                            body,
                                            call.terminal.clone().unwrap(),
                                            authority,
                                        ) {
                                            Ok(data) => (
                                                200,
                                                lasso_api::terminal_http::envelope(
                                                    &q.request_id,
                                                    data,
                                                ),
                                            ),
                                            Err(error) => lasso_api::terminal_http::failure(
                                                &q.request_id,
                                                error.status,
                                                error.code,
                                            ),
                                        }
                                    }
                                }
                            }
                            #[cfg(not(target_os = "linux"))]
                            {
                                lasso_api::terminal_http::failure(
                                    &q.request_id,
                                    422,
                                    "unsupported_capability",
                                )
                            }
                        };
                        if let Err((_status, value)) = call.reply.send(response) {
                            #[cfg(target_os = "linux")]
                            terminals.delivery_failed(&value["data"]);
                            #[cfg(not(target_os = "linux"))]
                            let _ = value;
                        }
                        continue;
                    }
                    if q.target == lasso_api::BUNDLE {
                        let reply = if public.current(&binding, &q) {
                            diagnostics_bundle::respond(&mut rt, &q, &d, &call.target)
                                .unwrap_or_else(|_| {
                                    (503, json!({"error":"diagnostics_unavailable"}))
                                })
                        } else {
                            (403, json!({"error":"permission_denied"}))
                        };
                        let _ = call.reply.send(reply);
                        continue;
                    }
                    if lasso_api::current_logs::endpoint(&q.target).is_some() {
                        let reply = if public.current(&binding, &q) {
                            current_log_http::respond(&mut rt, &q, &d, &call.target)
                                .unwrap_or_else(|_| (503, json!({"error":"logs_unavailable"})))
                        } else {
                            (403, json!({"error":"permission_denied"}))
                        };
                        let _ = call.reply.send(reply);
                        continue;
                    }
                    if lasso_api::direct::claimed(&q.target) {
                        let reply = if public.current(&binding, &q) {
                            direct_http::respond(&mut rt, &q, &d, &call.body)
                                .unwrap_or_else(|_| (503, json!({"error":"stdin_unavailable"})))
                        } else {
                            (403, json!({"error":"permission_denied"}))
                        };
                        let _ = call.reply.send(reply);
                        continue;
                    }
                    if coop {
                        let response = if d.status == 200
                            && d.effect.is_none()
                            && d.result == json!({"scheduledRoute":true})
                            && q.role == Role::Admin
                        {
                            scheduled.cooperative(&mut rt, &q, call.key.as_deref(), &call.body)
                        } else {
                            (403, json!({"error":"permission_denied"}))
                        };
                        let _ = call.reply.send(response);
                        continue;
                    }
                    if command_route {
                        if d.status == 200
                            && d.effect.is_none()
                            && d.result == json!({"scheduledRoute":true})
                            && q.role == Role::Admin
                            && (bool::from(public.admin.ct_eq(&call.actor))
                                || public.sessions.any_active(Role::Admin, |actor| {
                                    bool::from(actor.ct_eq(&call.actor))
                                }))
                        {
                            pending_commands.accept(&mut rt, &q, call);
                        } else {
                            let _ = call.reply.send((403, json!({"error":"permission_denied"})));
                        }
                        continue;
                    }
                    let mut shutdown_requested = false;
                    let reply = if lasso_api::runtime_control::route(&q.method, &q.target) {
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
                    } else if lasso_api::managed_update_http::route(&q).is_some() {
                        let expected = lasso_api::managed_update_http::authorize(&q)
                            .expect("classified managed update");
                        if expected.status != 200 {
                            (expected.status, expected.result)
                        } else if d.status != 200
                            || d.effect.is_some()
                            || d.result != expected.result
                        {
                            (403, json!({"error":"permission_denied"}))
                        } else {
                            managed_updates.handle_checked(&mut rt, &q, &call.actor, &|| {
                                !call.browser
                                    || public.sessions.role(&call.actor) == Some(Role::Admin)
                            })?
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
                    } else if lasso_api::operator_audit::claimed(&q.target) {
                        use lasso_api::operator_audit::Fault;
                        if call.stdio
                            || q.method != "GET"
                            || !matches!(call.role, Role::Admin | Role::Observer)
                            || d.status != 200
                            || d.effect.is_some()
                            || d.result != json!({"operatorAudit":true})
                        {
                            (403, json!({"error":"permission_denied"}))
                        } else {
                            let page = rt
                                .lifecycle_events()
                                .map_err(|_| Fault::Unavailable)
                                .and_then(|events| {
                                    audit_pages.page(
                                        &q.target,
                                        call.actor,
                                        q.role == Role::Admin,
                                        &q.digest,
                                        events,
                                    )
                                });
                            match page {
                                Ok(data) => operations::envelope(&q, data),
                                Err(Fault::Invalid) => (
                                    400,
                                    json!({"error":"invalid_request","code":"invalid_request"}),
                                ),
                                Err(Fault::Stale) => {
                                    (409, json!({"error":"binding_stale","code":"binding_stale"}))
                                }
                                Err(Fault::Unavailable) => (
                                    503,
                                    json!({"error":"source_unavailable","code":"source_unavailable"}),
                                ),
                            }
                        }
                    } else if lasso_api::inbox_alias::claimed(&q.target) {
                        inbox_pages::compatibility(&rt, &q, &d)
                    } else if lasso_api::inbox_http::target(&q.target) {
                        if lasso_api::inbox_http::allowed(&q)
                            && d.status == 200
                            && d.effect.is_none()
                            && d.result == json!({"inboxReview":q.method})
                        {
                            inbox_pages.handle(&mut rt, &q, &call)
                        } else {
                            (403, json!({"error":"permission_denied"}))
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
                    } else if q.target.split('?').next() == Some("/api/operator/v2/certificates") {
                        certificate_inventory::read(&rt, &q, &d)
                    } else if q.target.split('?').next()
                        == Some("/api/operator/v2/resource-samples")
                    {
                        resource_samples::read(&mut rt, &q, &d)
                    } else if q.target.split('?').next()
                        == Some("/api/operator/v2/health-check-samples")
                    {
                        http_history::read(&rt, &q, &d)
                    } else if lasso_api::event_page::route(&q.target) {
                        if !lasso_api::event_page::allowed(q.role)
                            || q.method != "GET"
                            || !q.body.is_null()
                            || d.effect.is_some()
                        {
                            (403, json!({"error":"permission_denied"}))
                        } else if lasso_api::event_page::parse(&q.target).is_none() {
                            (400, json!({"error":"invalid_request"}))
                        } else if d.status == 200 && d.result == json!({"managementRead":"events"})
                        {
                            (200, d.result)
                        } else {
                            (403, json!({"error":"permission_denied"}))
                        }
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
                            || !public.current(&binding, &q)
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
                        } else if !public.current(&binding, &q) {
                            (403, json!({"error":"permission_denied"}))
                        } else if expected.status != 200 {
                            (expected.status, expected.result)
                        } else {
                            if (operations.effects_pending()
                                || rt
                                    .inventory
                                    .services
                                    .keys()
                                    .any(|id| rt.command_occupies_service(id)))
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
                            && public.current(&binding, &q)
                        {
                            if action == "broker-inventory" {
                                operations.broker_rows(&rt, &q, call.inventory.as_deref())?
                            } else if action.starts_with("catalog-") {
                                operations.catalog(
                                    &mut rt,
                                    &q,
                                    &id,
                                    action,
                                    call.catalog.as_ref(),
                                )?
                            } else if action == "read"
                                && let Some(op) = rt.registration_operation(&q.binding, &id)
                            {
                                operations::catalog_receipt(&q, op)
                            } else if action.starts_with("registration-") {
                                operations.registration(
                                    &mut rt,
                                    &q,
                                    &id,
                                    action,
                                    call.manifest.as_deref(),
                                )?
                            } else if operations.removal_route(&q, &id, action, &call.actor) {
                                operations.removal_request(
                                    &mut rt,
                                    &q,
                                    &id,
                                    action,
                                    &call.actor,
                                    &call.body,
                                )?
                            } else if matches!(action, "history" | "diff" | "drift") {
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
                            } else if matches!(action, "security" | "mcp") {
                                operations.metadata(&q, &metadata_profiles, action)?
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
                        } else {
                            (403, json!({"error":"operation_denied"}))
                        }
                    } else {
                        let digest = rt.inventory.digest.clone();
                        let mut turn = |view: ReadinessTurn<'_>| {
                            ensure!(
                                engine.child.try_wait()?.is_none(),
                                "worker exited during readiness"
                            );
                            if deferred.is_some() {
                                return Ok(());
                            }
                            let Ok(work) = rx.try_recv() else {
                                return Ok(());
                            };
                            // Never look past an earlier mutation, login, or other read.
                            let health = match work {
                                Work::Request(req) if public_health(&req) => *req,
                                other => {
                                    deferred = Some(other);
                                    return Ok(());
                                }
                            };
                            if health.reply.is_closed() {
                                return Ok(());
                            }
                            if let Some(owner) = &custody {
                                owner.verify()?;
                            }
                            if !view.health_admitted() {
                                let _ = health.reply.send((403, json!({"error":"setup_required"})));
                                return Ok(());
                            }
                            let probe = health_query(
                                engine.epoch,
                                view.revision(),
                                &digest,
                                &health,
                                &binding,
                            )?;
                            match engine.exchange_within(
                                &probe,
                                serde_json::to_vec(&probe)?,
                                Duration::from_millis(200),
                            ) {
                                Ok(reply) => {
                                    // Enrollment can change while policy is answering.
                                    if let Some(owner) = &custody {
                                        owner.verify()?;
                                    }
                                    let response = if view.health_admitted() {
                                        (reply.status, reply.result)
                                    } else {
                                        (403, json!({"error":"setup_required"}))
                                    };
                                    let _ = health.reply.send(response);
                                    Ok(())
                                }
                                Err(err) => {
                                    let disconnected = matches!(
                                        err.downcast_ref::<mpsc::RecvTimeoutError>(),
                                        Some(mpsc::RecvTimeoutError::Disconnected)
                                    ) || engine.child.try_wait()?.is_some();
                                    let _ = engine.child.kill();
                                    let _ = engine.child.wait();
                                    if disconnected
                                        && restarts.len() < 5
                                        && Instant::now() >= retry_at
                                    {
                                        interrupted_read = Some(health);
                                    } else {
                                        let _ = health
                                            .reply
                                            .send((503, json!({"error":"worker_unavailable"})));
                                    }
                                    Err(err)
                                }
                            }
                        };
                        execute(&mut rt, d, call.key.as_deref(), &mut turn)?
                    };
                    let _ = call.reply.send(reply);
                    if shutdown_requested {
                        restart_doctors.shutdown(&mut rt, engine.epoch, &restart_auth)?;
                        doctors.shutdown(&mut rt, engine.epoch, &doctor_auth)?;
                        operations.shutdown_selected(&mut rt)?;
                        if custody.is_none() && !rt.broker_profile() {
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
fn main() -> Result<()> {
    serve(
        lasso_native::runtime::registration::Selection::fetch,
        live_catalog,
    )
}
#[tokio::main(worker_threads = 2)]
pub async fn serve(
    registration_source: RegistrationSource,
    catalog_source: CatalogSource,
) -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    #[cfg(target_os = "linux")]
    if args
        .first()
        .is_some_and(|p| p == "--inspect-enrolled-operator")
    {
        ensure!(
            args.len() == 2 && args[1].is_absolute(),
            "expected absolute workspace"
        );
        let generation = lasso_state::Workspace::inspect_enrolled_operator(&args[1])
            .map_err(|_| anyhow::anyhow!("operator enrollment refused"))?;
        println!(
            "{}",
            json!({"scope":"enrolled-operator-v1","generation":generation,"selectionAuthorized":false})
        );
        return Ok(());
    }
    let history = args
        .first()
        .is_some_and(|p| p == "--inspect-stopped-history");
    let accounting = history
        || args
            .first()
            .is_some_and(|p| p == "--inspect-stopped-accounting");
    let updates = accounting
        || args
            .first()
            .is_some_and(|p| p == "--inspect-settled-updates");
    let doctors = updates
        || args
            .first()
            .is_some_and(|p| p == "--inspect-settled-doctors");
    if doctors || args.first().is_some_and(|p| p == "--inspect-journals") {
        ensure!(
            args.len() == 2 && args[1].is_absolute(),
            "expected --inspect-journals ABSOLUTE_WORKSPACE"
        );
        let (generation, minimum, facts) =
            lasso_state::Workspace::inspect_with_files(&args[1], |snapshot, files| -> Result<_> {
                operations::Operations::inspect_settled(
                    snapshot.documents.get("operator-operations-v1").cloned(),
                )?;
                lasso_api::scheduled::Scheduled::inspect_settled(
                    &args[1].join(".service-lasso/native-state/workflows"),
                    snapshot,
                )
                .map_err(|_| anyhow::anyhow!("linked command journal refused"))?;
                if doctors {
                    lasso_native::runtime::inspect_settled_doctors(snapshot)
                        .map_err(|_| anyhow::anyhow!("Doctor journal refused"))?;
                }
                if updates {
                    lasso_native::runtime::inspect_settled_updates(snapshot)
                        .map_err(|_| anyhow::anyhow!("update journal refused"))?;
                }
                let facts = accounting
                    .then(|| lasso_native::runtime::inspect_stopped_accounting(snapshot))
                    .transpose()
                    .map_err(|_| anyhow::anyhow!("accounting refused"))?;
                if history {
                    lasso_native::runtime::inspect_stopped_history(snapshot, files)
                        .map_err(|_| anyhow::anyhow!("history refused"))?;
                }
                Ok((
                    snapshot.generation,
                    snapshot.minimum_reader_version(),
                    facts,
                ))
            })
            .map_err(|_| anyhow::anyhow!("workspace journal refused"))??;
        if let Some((metrics, queue)) = facts {
            println!(
                "{}",
                json!({"scope":if history {"operator-workflow-command-doctor-update-accounting-history-v6"}else{"operator-workflow-command-doctor-update-accounting-v5"},
                "generation":generation,"minimumReaderVersion":minimum,
                "metricsPresent":metrics,"queuePresent":queue,"selectionAuthorized":false})
            );
        } else if doctors {
            println!(
                "{}",
                json!({"scope":if updates {"operator-workflow-command-doctor-update-v4"}else{"operator-workflow-command-doctor-v3"},"generation":generation,
            "minimumReaderVersion":minimum,"selectionAuthorized":false})
            );
        } else {
            println!(
                "{}",
                json!({"scope":"operator-workflow-command-v2","generation":generation,"selectionAuthorized":false})
            );
        }
        return Ok(());
    }
    let artifact = lasso_state::ArtifactGuard::from_env()?;
    let artifact_tag = artifact.as_ref().map(|guard| guard.tag()).transpose()?;
    if std::env::var_os("LASSO_SUPERVISED_HTTP").is_some() {
        ensure!(
            args.first().is_some_and(|root| root.is_absolute()),
            "supervised HTTP requires a dedicated workspace"
        );
    }
    if setup_http::command(&args).await? {
        return Ok(());
    }
    #[cfg(not(target_os = "linux"))]
    anyhow::ensure!(
        std::env::var_os("LASSO_OWNED_BROKER_CATALOG").is_none()
            && std::env::var_os("LASSO_OWNED_BROKER_CACHE").is_none(),
        "unsupported owned Broker platform"
    );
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
    let http_mode = http_mcp::Mode::configured();
    let metadata_profiles = [
        (mcp, Role::McpReader),
        (audit, Role::AuditReader),
        (logs, Role::LogReader),
        (lifecycle, Role::Lifecycle),
        (configuration, Role::Configuration),
        (runtime_admin, Role::RuntimeAdmin),
        (updates_token, Role::Updates),
    ]
    .into_iter()
    .filter_map(|(key, role)| key.map(|_| role))
    .collect();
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
    if startup.prepared {
        ensure!(
            cfg!(target_os = "linux")
                && broker_profile
                && !validate_only
                && !stdio_enabled
                && !writable
                && args.len() == 4
                && [
                    "LASSO_NATIVE_BINDING_PIPE",
                    "LASSO_NATIVE_COMMAND_NONCE",
                    "LASSO_NATIVE_COMMAND_PARENT",
                    "LASSO_SUPERVISED_HTTP",
                    "LASSO_BROKER_STATUS_TARGET",
                    "LASSO_BROKER_STATUS_TOKEN"
                ]
                .iter()
                .all(|k| std::env::var_os(k).is_none())
                && ["LASSO_OWNED_BROKER_CATALOG", "LASSO_OWNED_BROKER_CACHE"]
                    .iter()
                    .all(|k| std::env::var_os(k).is_some()),
            "unsupported prepared checkout profile"
        );
    }
    // A dedicated retained HTTP parent supplies a fixed private frame
    // before handing stdin back to the usual EOF lifetime watcher.
    let mut continuation = None;
    let mut supervised = None;
    if let Some(mode) = std::env::var_os("LASSO_SUPERVISED_HTTP") {
        ensure!(
            !validate_only
                && !stdio_enabled
                && !broker_profile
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
    let public = PublicActors {
        sessions: sessions.clone(),
        admin,
        observer,
    };
    #[cfg(target_os = "linux")]
    let mut managed = operator_host::Host::configured(&args, broker_profile)?;
    #[cfg(target_os = "linux")]
    let owned = managed.is_some();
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
        ensure!(
            !broker_profile
                || (custody.is_none() && std::env::var_os("LASSO_NATIVE_BINDING_PIPE").is_none()),
            "unsupported native custody with Broker"
        );
        let admit = |rt: &Runtime| {
            operations::Operations::load(rt)?;
            let s = lasso_api::scheduled::Scheduled::open(rt)?;
            let coverage = s.coverage()?;
            Ok((s, coverage))
        };
        let (mut rt, scheduled) = if broker_profile {
            ensure!(
                !writable && args.len() == 4,
                "unsupported Broker profile combination"
            );
            #[cfg(target_os = "linux")]
            let host = managed.as_mut();
            #[cfg(not(target_os = "linux"))]
            let host: Option<&mut ()> = None;
            if let Some(_host) = host {
                #[cfg(target_os = "linux")]
                {
                    // Attach and admit run sequentially under the same workspace lease.
                    let broker = std::cell::RefCell::new(_host);
                    Runtime::open_managed_checked(
                        &args[0],
                        &args[1],
                        &args[2],
                        |w| broker.borrow_mut().attach(w, false),
                        |rt| {
                            if startup.prepared {
                                ensure!(
                                    rt.broker_setup_state()?
                                        == lasso_state::BrokerSetupState::Initialized
                                        && broker.borrow_mut().login_profile(rt)?.acknowledged
                                            == Some(true),
                                    "prepared checkout requires acknowledged setup"
                                );
                                rt.admit_prepared_checkout()?;
                            }
                            admit(rt)
                        },
                    )?
                }
                #[cfg(not(target_os = "linux"))]
                unreachable!()
            } else {
                let target = std::env::var("LASSO_BROKER_STATUS_TARGET").ok();
                let token = std::env::var("LASSO_BROKER_STATUS_TOKEN").ok();
                Runtime::open_broker_checked(
                    &args[0],
                    &args[1],
                    &args[2],
                    target
                        .zip(token)
                        .map(|(target, token)| lasso_native::runtime::BrokerProbe {
                            target,
                            token,
                            status: Box::new(setup_http::probe),
                        }),
                    admit,
                )?
            }
        } else if let Some(proof) = continuation.as_ref() {
            Runtime::open_continuation_checked(&args[0], &args[1], &args[2], proof, admit)?
        } else if let Some(custody) = &custody {
            Runtime::open_custody_checked(&args[0], &args[1], &args[2], writable, custody, admit)?
        } else {
            Runtime::open_checked(&args[0], &args[1], &args[2], writable, admit)?
        };
        let operations = operations::Operations::open(&mut rt)?;
        // Generated Broker workspaces have a separate enrollment owner and
        // no ordinary lifecycle checkpoint until setup has completed.
        if !rt.broker_profile() {
            let instance = if let Some(key) = supervised {
                let record = rt.publish_supervised_artifact_instance(
                    &key,
                    &admin,
                    &format!("http://{origin}"),
                    continuation.as_ref(),
                    artifact_tag.clone(),
                )?;
                session.supervised_id(&record)?;
                record
            } else {
                rt.publish_artifact_instance(
                    session.id(),
                    &format!("http://{origin}"),
                    artifact_tag.clone(),
                )?
            };
            session.bind(instance.clone())?;
            if std::env::var_os("LASSO_NATIVE_BINDING_PIPE").is_some_and(|v| v == "1") {
                println!(
                    "{}",
                    json!({"event":"native-binding","pid":std::process::id(),"binding":instance})
                );
            }
            *native_owner
                .lock()
                .map_err(|_| anyhow::anyhow!("native instance publication unavailable"))? =
                Some(instance);
        }
        let (channel, engine, path) = if let Some(config) = args.get(4) {
            let (channel, engine, path) =
                updates::Channel::open(config, &args[0], &args[1], &args[3])?;
            (Some(channel), engine, path)
        } else {
            (None, Engine::new(&args[3], 1)?, args[3].clone())
        };
        rt.watch_owner_stop(stop)?;
        let startup_result = (|| -> Result<()> {
            #[cfg(target_os = "linux")]
            if startup.prepared && !rt.owner_stopping() {
                ensure!(
                    rt.broker_setup_state()? == lasso_state::BrokerSetupState::Initialized
                        && managed
                            .as_mut()
                            .context("missing managed Broker")?
                            .login_profile(&rt)?
                            .acknowledged
                            == Some(true),
                    "prepared checkout requires acknowledged setup"
                );
                rt.start_prepared_checkout(rt.revision(), false)?;
            }
            if startup.autostart
                && !rt.owner_stopping()
                && (!rt.broker_profile()
                    || rt.broker_setup_state()? == lasso_state::BrokerSetupState::Initialized)
            {
                rt.apply_startup()?;
            }
            Ok(())
        })();
        if let Err(error) = startup_result
            && !(error.is::<lasso_native::runtime::OwnerStopping>() && rt.owner_stopping())
        {
            return Err(error);
        }
        let mut ready = json!({"event":"ready","api":format!("http://{origin}"),"pid":engine.child.id(),"epoch":engine.epoch});
        if let Some(value) = challenge {
            ready["viewerChallenge"] = json!(value);
        }
        if !stdio_enabled && !rt.owner_stopping() {
            println!("{ready}");
        }
        actor(
            rt,
            path,
            engine,
            channel,
            rx,
            OwnerIdentity {
                doctor_auth,
                metadata_profiles,
                http_mode,
                public,
                binding,
                session,
                custody: custody.as_ref(),
                operations,
                scheduled,
                #[cfg(target_os = "linux")]
                managed,
            },
        )
    });
    let app = Router::new()
        .fallback(handler)
        .layer(axum::extract::DefaultBodyLimit::max(65536))
        .layer(axum::middleware::from_fn(operator_no_store))
        .with_state(App {
            http_mcp: http_mode,
            registration_source,
            catalog_source,
            fetch_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(4)),
            #[cfg(target_os = "linux")]
            managed: owned,
            broker_profile,
            native,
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
    fn terminal_worker_frames_exclude_private_urls_credentials_approvals_and_input() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        let catalog = root.path().join("catalog");
        std::fs::create_dir(&catalog).unwrap();
        let custodian = root.path().join("custodian");
        std::fs::write(&custodian, b"never launched").unwrap();
        let mut runtime = Runtime::open(&workspace, &catalog, &custodian).unwrap();
        for (method, suffix) in [
            ("GET", ""),
            ("GET", "/output?after=123"),
            ("POST", "/attach"),
            ("POST", "/input/preview"),
            ("POST", "/input/enable"),
            ("POST", "/input"),
            ("POST", "/resize"),
            ("POST", "/input/disable"),
            ("POST", "/detach"),
        ] {
            let (reply, _) = oneshot::channel();
            let call = Call {
                terminal: Some(lasso_api::terminal_http::Keys::default()),
                browser: false,
                stdio: false,
                catalog: None,
                manifest: None,
                inventory: None,
                method: method.into(),
                target: format!("/api/operator/v2/services/private-url-canary/terminal{suffix}"),
                body: json!({"dataBase64":"cHJpdmF0ZS1ieXRlcy1jYW5hcnk=","confirmationResponse":"private-approval-canary","actionId":"service_recovery_doctor"}),
                role: Role::Admin,
                key: None,
                actor: [1; 32],
                reply,
            };
            let mut q = query(&mut runtime, 1, &call, "context").unwrap();
            let mut pages = lasso_api::fleet::Pages::default();
            capture_doctor_sources(&runtime, &mut q, &mut pages, &call, true);
            assert!(q.body.is_null() && q.services.is_empty() && q.audit.is_empty());
            assert_eq!(q.decide().unwrap().status, 200);
            let serialized = serde_json::to_string(&q).unwrap();
            for private in [
                "private-url-canary",
                "cHJpdmF0ZS1ieXRlcy1jYW5hcnk=",
                "private-approval-canary",
                "dataBase64",
                "confirmationResponse",
                "service_recovery_doctor",
            ] {
                assert!(!serialized.contains(private));
            }
            assert!(!q.target.contains('?'));
        }
        runtime.shutdown().unwrap();
    }
    #[test]
    fn pending_effects_do_not_add_recovery_to_unrelated_fleet_reads() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        let catalog = root.path().join("catalog");
        std::fs::create_dir(&catalog).unwrap();
        let custodian = root.path().join("custodian");
        std::fs::write(&custodian, b"never launched").unwrap();
        let mut runtime = Runtime::open(&workspace, &catalog, &custodian).unwrap();
        let (reply, _) = oneshot::channel();
        let call = Call {
            terminal: None,
            browser: false,
            stdio: false,
            catalog: None,
            manifest: None,
            inventory: None,
            method: "GET".into(),
            target: "/api/operator/v2/runtime/availability?actions=extended".into(),
            body: V::Null,
            role: Role::Admin,
            key: None,
            actor: [1; 32],
            reply,
        };
        let mut q = query(&mut runtime, 1, &call, "context").unwrap();
        let mut pages = lasso_api::fleet::Pages::default();
        capture_doctor_sources(&runtime, &mut q, &mut pages, &call, false);
        let expected = q.body.clone();
        capture_doctor_sources(&runtime, &mut q, &mut pages, &call, true);
        assert!(
            chrono::DateTime::parse_from_rfc3339(q.body["fleetSource"]["at"].as_str().unwrap())
                .is_ok()
        );
        q.body["fleetSource"]["at"] = expected["fleetSource"]["at"].clone();
        assert_eq!(q.body, expected);
        assert!(q.body["fleetSource"].get("recovery").is_none());
        assert_eq!(lasso_api::fleet::decide(&q).unwrap().status, 200);
        runtime.shutdown().unwrap();
    }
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
                method: method.into(),
                target: target.into(),
                terminal: None,
                browser: false,
                stdio: false,
                catalog: None,
                manifest: None,
                inventory: None,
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
            terminal: None,
            browser: false,
            stdio: false,
            catalog: None,
            manifest: None,
            inventory: None,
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
            method: "PATCH".into(),
            target: format!("/api/operator/v2/inbox/{}", "a".repeat(64)),
            ..call
        };
        let redacted = query(&mut rt, 1, &review, "binding").unwrap();
        assert!(redacted.body.is_null());
        assert!(
            !serde_json::to_string(&redacted)
                .unwrap()
                .contains("private-reason")
        );
        let review = Call {
            method: "POST".into(),
            target: "/api/operator/actions/record".into(),
            ..review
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
