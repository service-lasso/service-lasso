//! Private policy protocol. No raw headers, process environment or workspace paths.
mod mcp;
use anyhow::{Result, ensure};
use lasso_engine_prototype::{Request, server::route};
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
#[derive(Serialize, Deserialize, Debug, PartialEq, Clone, Copy)]
pub enum Role {
    Anonymous,
    McpReader,
    Observer,
    Admin,
}
#[derive(Serialize, Deserialize)]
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
        if !matches!(action, "start" | "stop" | "restart" | "install")
            || !self.services.iter().any(|s| s["id"] == id)
        {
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
            return Ok(self.response(200,json!({"service":"service-lasso","status":"ok","mode":"development","api":{"status":"up","version":env!("CARGO_PKG_VERSION")}})));
        }
        if self.role == Role::Anonymous {
            return Ok(self.reject(401, "authentication_required"));
        }
        if self.role == Role::McpReader || path == "/api/mcp" {
            if self.role != Role::McpReader || self.method != "POST" || self.target != "/api/mcp" {
                return Ok(self.reject(403, "permission_denied"));
            }
            let (status, v) = mcp::respond(self);
            return Ok(self.response(status, v));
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
        if path == "/api/services" {
            return Ok(self.response(200, json!({"services":self.services})));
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
                        (chrono::Utc::now() + chrono::Duration::seconds(60))
                            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                    );
                }
                if path.ends_with("/discovery") {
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
