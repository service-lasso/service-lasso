//! Private policy protocol. No raw headers, process environment or workspace paths.
pub mod action_forms;
pub mod action_requests;
pub mod action_responses;
mod audit;
pub mod audit_http;
pub mod current_logs;
pub const BUNDLE: &str = "/api/diagnostics/bundle";
pub fn bundle_policy(q: &Query) -> Decision {
    if q.role != Role::Admin {
        q.reject(403, "permission_denied")
    } else if q.method != "GET" || q.target != BUNDLE {
        q.reject(400, "invalid_request")
    } else {
        q.response(200, json!({"diagnosticsBundle":true}))
    }
}
mod dagu;
pub use dagu::external_occurrence;
mod dashboard;
mod dependencies;
mod dependency_http;
mod diagnostics;
pub mod direct;
pub mod discovery;
pub mod doctor;
pub mod fleet;
mod history;
mod http;
pub mod inbox_alias;
pub mod inbox_http;
pub mod managed_update_http;
mod mcp;
pub use mcp::http_info;
pub mod mcp_logs;
pub mod observability;
pub mod operator;
pub mod operator_audit;
pub mod queue_http;
pub mod restart_doctor;
pub mod runtime_control;
pub mod scheduled;
pub mod service_config;
pub mod service_meta;
pub mod terminal_http;
pub mod update_http;
pub mod wire;
use anyhow::{Context, Result, ensure};
use lasso_engine_prototype::{Request, server::route};
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
#[derive(Serialize, Deserialize, Debug, PartialEq, Clone, Copy)]
pub enum Role {
    Anonymous,
    McpReader,
    AuditReader,
    LogReader,
    Lifecycle,
    Configuration,
    RuntimeAdmin,
    Updates,
    Observer,
    Admin,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub epoch: u64,
    pub revision: u64,
    pub request_id: String,
    pub role: Role,
    pub method: String,
    pub target: String,
    pub body: V,
    pub services: Vec<V>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audit: Vec<V>,
    pub digest: String,
    pub binding: String,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub epoch: u64,
    pub revision: u64,
    pub request_id: String,
    pub status: u16,
    pub result: V,
    pub effect: Option<Effect>,
}
#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    pub action: String,
    pub service_id: String,
}
pub mod event_page;
pub fn management_allowed(role: Role, read: &str) -> bool {
    role == Role::Admin || (role == Role::Observer && read == "telemetry")
}
pub fn management_read(target: &str) -> Option<&'static str> {
    match target {
        "/api/workflows/registry" => Some("registry"),
        "/api/services/%40secretsbroker/operations/telemetry"
        | "/api/services/@secretsbroker/operations/telemetry" => Some("telemetry"),
        "/api/services/%40secretsbroker/lifecycle/status"
        | "/api/services/@secretsbroker/lifecycle/status" => Some("broker"),
        _ => None,
    }
}
impl Query {
    fn response(&self, status: u16, result: V) -> Decision {
        Decision {
            epoch: self.epoch,
            revision: self.revision,
            request_id: self.request_id.clone(),
            status,
            result,
            effect: None,
        }
    }
    fn reject(&self, status: u16, code: &str) -> Decision {
        self.response(status, json!({"error":code,"code":code}))
    }
    pub fn effect(&self) -> Option<Effect> {
        if self.role != Role::Admin || self.method != "POST" || self.body != json!({"confirm":true})
        {
            return None;
        }
        let (id, action) = self
            .target
            .strip_prefix("/api/services/")?
            .split_once('/')?;
        let id = id.replace("%40", "@");
        let action = match action {
            "config" => "configure",
            "start" | "stop" | "restart" | "install" => action,
            _ => return None,
        };
        if !self.services.iter().any(|s| s["id"] == id) {
            return None;
        }
        Some(Effect {
            service_id: id,
            action: action.into(),
        })
    }
    pub fn decide(&self) -> Result<Decision> {
        ensure!(
            self.epoch > 0 && !self.request_id.is_empty(),
            "invalid policy envelope"
        );
        let path = self.target.split('?').next().unwrap_or("");
        if self.method == "GET" && path == "/api/health" {
            return Ok(self.response(200,json!({"service":"service-lasso","status":"ok","mode":"development","api":{"status":"up","version":env!("SERVICE_LASSO_BUILD_VERSION")}})));
        }
        if self.method == "GET" && path == "/api/runtime/capabilities" {
            return Ok(self.response(200, discovery::capabilities(&self.services)));
        }
        if self.role == Role::Anonymous {
            return Ok(self.reject(401, "authentication_required"));
        }
        if terminal_http::claimed(&self.target) {
            return Ok(terminal_http::policy(self));
        }
        if let Some(decision) = restart_doctor::decide(self) {
            return Ok(decision);
        }
        if let Some(decision) = doctor::decide(self) {
            return Ok(decision);
        }
        if runtime_control::route(&self.method, &self.target) {
            return Ok(runtime_control::authorize(self));
        }
        if matches!(
            self.role,
            Role::McpReader
                | Role::AuditReader
                | Role::LogReader
                | Role::Lifecycle
                | Role::Configuration
                | Role::RuntimeAdmin
                | Role::Updates
        ) || path == "/api/mcp"
        {
            if !matches!(
                self.role,
                Role::McpReader
                    | Role::AuditReader
                    | Role::LogReader
                    | Role::Lifecycle
                    | Role::Configuration
                    | Role::RuntimeAdmin
                    | Role::Updates
            ) || self.method != "POST"
                || self.target != "/api/mcp"
            {
                return Ok(self.reject(403, "permission_denied"));
            }
            let (status, v) = mcp::respond(self);
            return Ok(self.response(status, v));
        }
        if self.target == BUNDLE {
            return Ok(bundle_policy(self));
        }
        if current_logs::endpoint(&self.target).is_some() {
            return Ok(current_logs::policy(self));
        }
        if direct::claimed(&self.target) {
            return Ok(direct::policy(self));
        }
        if self.target.starts_with("/api/native/v3/workflows/")
            || scheduled::route(self)
            || self.target.starts_with("/api/native/command-runs/")
        {
            return Ok(if self.role == Role::Admin {
                self.response(200, json!({"scheduledRoute":true}))
            } else {
                self.reject(403, "permission_denied")
            });
        }
        if event_page::route(&self.target) {
            if !event_page::allowed(self.role) || self.method != "GET" {
                return Ok(self.reject(403, "permission_denied"));
            }
            if !self.body.is_null() || event_page::parse(&self.target).is_none() {
                return Ok(self.reject(400, "invalid_request"));
            }
            return Ok(self.response(200, json!({"managementRead":"events"})));
        }
        if let Some(read) = management_read(&self.target) {
            if !management_allowed(self.role, read) || self.method != "GET" {
                return Ok(self.reject(403, "permission_denied"));
            }
            return Ok(self.response(200, json!({"managementRead":read})));
        }
        if service_config::route(&self.method, &self.target).is_some() {
            return Ok(if service_config::allowed(self) {
                self.response(200, json!({"serviceConfig":true}))
            } else {
                self.reject(403, "permission_denied")
            });
        }
        if let Some(id) = service_meta::operator_target(&self.target) {
            return Ok(if service_meta::allowed(self) {
                self.response(200, json!({"operatorMeta":id,"method":self.method}))
            } else {
                self.reject(403, "permission_denied")
            });
        }
        if operator_audit::claimed(&self.target) {
            return Ok(
                if self.method == "GET" && matches!(self.role, Role::Admin | Role::Observer) {
                    self.response(200, json!({"operatorAudit":true}))
                } else {
                    self.reject(403, "permission_denied")
                },
            );
        }
        if inbox_alias::claimed(&self.target) {
            return Ok(
                if self.method == "GET" && matches!(self.role, Role::Admin | Role::Observer) {
                    self.response(200, json!({"inboxAlias":true}))
                } else {
                    self.reject(403, "permission_denied")
                },
            );
        }
        if inbox_http::target(&self.target) {
            return Ok(if inbox_http::allowed(self) {
                self.response(200, json!({"inboxReview":self.method}))
            } else {
                self.reject(403, "permission_denied")
            });
        }
        if queue_http::classified(self) {
            return Ok(if queue_http::permitted(self) {
                self.response(200, json!({"queueReview":self.method}))
            } else {
                self.reject(403, "permission_denied")
            });
        }
        if service_meta::route(self).is_some() {
            return Ok(self.response(200, json!({"serviceMeta":true})));
        }
        if self.method == "PATCH" && path.ends_with("/meta") {
            return Ok(self.reject(403, "permission_denied"));
        }
        if let Some(response) = managed_update_http::authorize(self) {
            return Ok(response);
        }
        if let Some(response) = update_http::authorize(self) {
            return Ok(response);
        }
        if let Some(response) = fleet::decide(self) {
            return Ok(response);
        }
        if let Some((id, action)) = operator::route(self) {
            return Ok(self.response(200, json!({"operatorRoute":action,"id":id})));
        }
        if self.method == "POST" {
            if self.role != Role::Admin {
                return Ok(self.reject(403, "permission_denied"));
            }
            let Some(effect) = self.effect() else {
                return Ok(self.reject(400, "invalid_or_unconfirmed_action"));
            };
            let mut d = self.response(200, V::Null);
            d.effect = Some(effect);
            return Ok(d);
        }
        if self.method != "GET" {
            return Ok(self.reject(405, "method_not_allowed"));
        }
        if path == "/api/operator/v2/certificates" {
            return Ok(if matches!(self.role, Role::Admin | Role::Observer) {
                self.response(200, json!({"certificateInventory":true}))
            } else {
                self.reject(403, "permission_denied")
            });
        }
        if path == "/api/operator/v2/resource-samples" {
            return Ok(if matches!(self.role, Role::Admin | Role::Observer) {
                self.response(200, json!({"resourceSamples":true}))
            } else {
                self.reject(403, "permission_denied")
            });
        }
        if path == "/api/operator/v2/health-check-samples" {
            return Ok(if matches!(self.role, Role::Admin | Role::Observer) {
                self.response(200, json!({"httpHistory":true}))
            } else {
                self.reject(403, "permission_denied")
            });
        }
        if let Some(response) = observability::read(self, path) {
            return Ok(response);
        }
        if path == "/api/dashboard" || path.starts_with("/api/dashboard/") {
            return Ok(dashboard::read(self));
        }
        if let Some(response) = update_http::read(self, path) {
            return Ok(response);
        }
        if let Some(result) = dependency_http::read(self, path) {
            return Ok(result);
        }
        if path == "/api/services" {
            return Ok(self.response(200, json!({"services":self.services})));
        }
        if let Some(remaining) = path.strip_prefix("/api/operator/v2/services/") {
            let (sid, sub) = remaining.split_once('/').unwrap_or((remaining, ""));
            let id = sid.replace("%40", "@");
            let Some(s) = self.services.iter().find(|s| s["id"] == id) else {
                return Ok(self.reject(404, "unknown_service"));
            };
            let data = match sub {
                "config/backups" | "config/drift" | "logs" => {
                    return Ok(self.reject(403, "permission_denied"));
                }
                "" => {
                    let mut view = self.clone();
                    view.services = vec![s.clone()];
                    view.target = "/api/operator/v2/services".into();
                    let page = view.decide()?;
                    let summary = page.result["data"]["rows"][0].clone();
                    let available = json!({"available":true,"supported":true,"reasonCode":null});
                    let dependencies=s["dependencies"].as_array().into_iter().flatten().map(|dep|json!({"fromServiceId":dep,"toServiceId":id,"kind":"service","state":if self.services.iter().any(|item|item["id"]==*dep){"satisfied"}else{"blocked"}})).collect::<Vec<_>>();
                    let endpoints=s["ports"].as_object().into_iter().flatten().filter(|(_,n)|n.as_u64().is_some_and(|v|(1..65536).contains(&v))).map(|(label,port)|json!({"label":label,"port":port,"protocol":"tcp","availability":available})).collect::<Vec<_>>();
                    json!({"summary":summary,"provider":{"role":if s["role"]=="provider"{"provider"}else{"service"},"availability":available},"dependencies":dependencies,"endpoints":endpoints,"variableMetadata":[],"setupMetadata":[],"actionMetadata":[]})
                }
                "lifecycle-availability" if self.role == Role::Observer => {
                    return Ok(self.reject(403, "permission_denied"));
                }
                "lifecycle-availability" => {
                    json!({"serviceId":id,"definitionRevision":null,"generation":null,"modelEpoch":null,"capabilities":[],"mutationBindings":[],"availability":{"supported":false,"available":false,"reasonCode":"unsupported_capability"}})
                }
                _ => return Ok(self.reject(404, "unsupported_route")),
            };
            return Ok(self.response(200,json!({"contractVersion":"service-lasso-operator.v2","requestId":self.request_id,"generatedAt":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"data":data})));
        }
        if !path.starts_with("/api/operator/v2/") {
            return Ok(self.reject(404, "unsupported_route"));
        }
        let snapshot: Request = serde_json::from_value(
            json!({"schemaVersion":"service-lasso-rust-snapshot.v1","platform":std::env::consts::OS,"arch":std::env::consts::ARCH,
   "services":self.services.iter().map(|s|json!({"id":s["id"],"name":s["name"],"description":s["description"],"depend_on":s["dependencies"]})).collect::<Vec<_>>()}),
        )?;
        snapshot.validate().map_err(anyhow::Error::msg)?;
        let (status, mut v) = route(&snapshot, &self.method, &self.target, true);
        if status == 200 {
            if v.get("requestId").is_some() {
                v["requestId"] = json!(self.request_id)
            }
            if path.ends_with("/reconciliation-context") {
                for key in [
                    "instanceBinding",
                    "workspaceBinding",
                    "actorBinding",
                    "clientBinding",
                ] {
                    v["context"][key] = json!(self.binding)
                }
            } else {
                let data = &mut v["data"];
                if data.get("snapshotId").is_some() {
                    data["snapshotId"] = json!(format!("native-{}-{}", self.epoch, self.revision));
                    data["sourceRevision"] = json!(self.digest);
                    data["expiresAt"] = json!(
                        (chrono::DateTime::from_timestamp(
                            (chrono::Utc::now().timestamp() / 60 + 2) * 60,
                            0
                        )
                        .context("snapshot clock")?)
                        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                    );
                }
                if path.ends_with("/discovery") {
                    data["supportedJourneys"] = json!(["overview", "graph", "detail"]);
                    let mut entry = data["capabilities"][0].clone();
                    entry["id"] = json!("read_detail");
                    data["capabilities"].as_array_mut().unwrap().push(entry);
                    if self.role == Role::Admin {
                        data["supportedJourneys"]
                            .as_array_mut()
                            .unwrap()
                            .push(json!("logs"));
                        let mut logs = data["capabilities"][0].clone();
                        logs["id"] = json!("read_logs");
                        logs["requiredScopes"] =
                            json!(["service-lasso:read", "service-lasso:logs:read"]);
                        data["capabilities"].as_array_mut().unwrap().push(logs);
                    }
                    service_meta::advertise(self, data);
                    inbox_http::advertise(self, data);
                    queue_http::advertise(self, data);
                    data["metadataRevision"] = json!(self.digest);
                    data["modelEpoch"] = json!(self.epoch.to_string())
                }
                if let Some(rows) = data.get_mut("rows").and_then(V::as_array_mut) {
                    for row in rows {
                        let Some(service) =
                            self.services.iter().find(|s| s["id"] == row["serviceId"])
                        else {
                            continue;
                        };
                        let state = &service["lifecycle"];
                        if path.ends_with("/services") {
                            row["capabilityIds"] =
                                json!(["read_overview", "read_graph", "read_detail"]);
                            row["definitionRevision"] = json!(self.digest);
                            row["generation"] = json!(self.revision.to_string());
                            row["modelEpoch"] = json!(self.epoch.to_string());
                            for field in ["installed", "configured", "running"] {
                                row[field] = json!(match state[field].as_bool() {
                                    Some(true) => "yes",
                                    Some(false) => "no",
                                    None => "unknown",
                                })
                            }
                            row["healthStatus"] = json!(match (
                                state["running"].as_bool(),
                                state["healthy"].as_bool()
                            ) {
                                (Some(true), Some(true)) => "healthy",
                                (Some(true), Some(false)) => "unhealthy",
                                _ => "unknown",
                            });
                        } else if path.ends_with("/stack-runtime") {
                            row["uptimeMs"] = state["uptimeMs"].clone();
                            row["restartCount"] = state["restartCount"].clone();
                        }
                    }
                }
            }
        }
        Ok(self.response(status, v))
    }
}

pub fn guarded_tool(role: Role, name: &str) -> bool {
    match name {
        "service_lasso_check_updates"
        | "service_lasso_download_update"
        | "service_lasso_install_update" => role == Role::Updates,
        "service_lasso_start_all" | "service_lasso_stop_all" => role == Role::RuntimeAdmin,
        "service_lasso_reload_runtime" => role == Role::Lifecycle,
        "service_lasso_set_autostart" => role == Role::Configuration,
        "service_lasso_start_service"
        | "service_lasso_stop_service"
        | "service_lasso_restart_service" => role == Role::Lifecycle,
        "service_lasso_run_setup_step"
        | "service_lasso_install_service"
        | "service_lasso_configure_service" => role == Role::Configuration,
        "service_lasso_operation_status"
        | "service_lasso_list_operations"
        | "service_lasso_cancel_operation" => matches!(
            role,
            Role::Lifecycle | Role::Configuration | Role::RuntimeAdmin | Role::Updates
        ),
        _ => false,
    }
}

#[cfg(target_os = "linux")]
pub mod broker_bootstrap;
pub mod config_history;
pub mod config_patch;
#[cfg(target_os = "linux")]
pub mod operator_profile;
