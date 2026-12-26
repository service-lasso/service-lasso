//! The policy worker selects only a fixed read. The supervisor owns the source.
use super::{Duration, Json, Response, Result, Runtime, V, ensure, error, hash, json};
use lasso_broker::{Auth, Client, Options, resolve};
use std::sync::Arc;
pub struct Broker {
    client: Client,
    slots: tokio::sync::Semaphore,
}
impl Broker {
    pub fn enrolled(reserved: &[[u8; 32]]) -> Result<Option<Arc<Self>>> {
        let target = std::env::var_os("LASSO_BROKER_STATUS_TARGET");
        let token = std::env::var_os("LASSO_BROKER_STATUS_TOKEN");
        if target.is_none() && token.is_none() {
            return Ok(None);
        }
        let invalid = || anyhow::anyhow!("invalid private Broker enrollment");
        let target = target
            .as_ref()
            .and_then(|s| s.to_str())
            .ok_or_else(invalid)?;
        let token = token
            .as_ref()
            .and_then(|s| s.to_str())
            .ok_or_else(invalid)?;
        ensure!(
            token.trim() == token && !reserved.contains(&hash(token.as_bytes())),
            "distinct Broker credential required"
        );
        let mut options = Options::default();
        match target.split_once(':') {
            Some(("tcp", v)) => options.manifest_port = Some(v.parse().map_err(|_| invalid())?),
            Some(("unix", v)) => options.socket = Some(v),
            Some(("pipe", v)) => options.pipe = Some(v),
            _ => return Err(invalid()),
        }
        let client = Client::new(
            resolve(options).map_err(|_| invalid())?,
            Auth::TokenHeader,
            token,
            Duration::from_secs(5),
        )
        .map_err(|_| invalid())?;
        Ok(Some(Arc::new(Self {
            client,
            slots: tokio::sync::Semaphore::new(4),
        })))
    }
    pub async fn inventory(&self) -> Option<Vec<lasso_broker::Metadata>> {
        let _slot = self.slots.try_acquire().ok()?;
        self.client.inventory().await.ok()
    }
    pub async fn events(&self, page: &lasso_broker::EventPage) -> Response {
        use axum::response::IntoResponse;
        let Ok(_guard) = self.slots.try_acquire() else {
            return error(503, "broker_busy");
        };
        let Ok(value) = self.client.events(page).await else {
            return error(503, "broker_unavailable");
        };
        let parse = |s: &str| chrono::DateTime::parse_from_rfc3339(s).ok();
        let (start, end) = page.time_range();
        let valid = |row: &V| {
            row["ts"].as_str().and_then(parse).is_some_and(|t| {
                start.is_none_or(|s| parse(s).is_some_and(|v| t >= v))
                    && end.is_none_or(|s| parse(s).is_some_and(|v| t <= v))
            })
        };
        if value["generatedAt"].as_str().and_then(parse).is_none()
            || !value["events"]
                .as_array()
                .is_some_and(|rows| rows.iter().all(valid))
        {
            return error(503, "broker_unavailable");
        }
        ([("cache-control", "no-store")], Json(value)).into_response()
    }
    pub async fn read(&self, telemetry: bool) -> Response {
        use axum::response::IntoResponse;
        let Ok(_guard) = self.slots.try_acquire() else {
            return error(503, "busy");
        };
        if telemetry {
            return match self.client.telemetry().await {
                Ok(v)
                    if v["generatedAt"]
                        .as_str()
                        .is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok()) =>
                {
                    ([(axum::http::header::CACHE_CONTROL, "no-store")], Json(v)).into_response()
                }
                _ => error(503, "broker_unavailable"),
            };
        }
        match self.client.status().await{
            Ok(s)=>Json(json!({"serviceId":"@secretsbroker","outcome":if s.ready{"ready"}else{"unavailable"},"key":{"available":s.key_available,"secretCount":s.secret_count}})).into_response(),
            Err(_)=>error(503,"broker_unavailable")
        }
    }
}
fn identifier(value: &V) -> bool {
    value.as_str().is_some_and(|s| {
        !s.is_empty()
            && s.len() <= 512
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"@._-".contains(&c))
    })
}
pub fn registry(rt: &Runtime) -> Option<V> {
    let mut discovered = Vec::new();
    let mut bytes = 0usize;
    let mut steps = 0usize;
    for (id, manifest) in &rt.inventory.services {
        if manifest.get("actions").is_none() {
            continue;
        }
        let root = rt.inventory.root.join(id);
        for action in manifest["actions"].as_object()?.values() {
            let schedules = action["schedules"].as_object().map_or(0, |v| v.len());
            let count = action["steps"].as_array().map_or(1, |v| v.len().max(1));
            steps = steps.checked_add(count.checked_mul(schedules)?)?;
            let size = serde_json::to_vec(action).ok()?.len() + root.as_os_str().len() * 2;
            bytes = bytes.checked_add(size.checked_mul(schedules)?)?;
            if steps > 2048 || bytes > 2 * 1024 * 1024 {
                return None;
            }
        }
        discovered.push(json!({"manifest":manifest,"serviceRoot":root.to_str()?,"manifestPath":root.join("service.json").to_str()?}));
    }
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut result = lasso_workflows::build_registry(&discovered, &now).ok()?;
    let rows = result["workflows"].as_array_mut()?;
    if rows.len() > 1024 {
        return None;
    }
    for item in rows {
        for k in ["id", "serviceId", "actionId", "scheduleId"] {
            if !identifier(&item[k]) {
                return None;
            }
        }
        let cron = item["cron"].as_str()?;
        if cron.len() > 128
            || !cron
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" *,-/?#".contains(&b))
        {
            return None;
        }
        if let Some(zone) = item.get("timezone") {
            lasso_workflows::calendar::validate("* * * * *", zone.as_str()?).ok()?;
        }
        if item
            .get("concurrencyPolicy")
            .is_some_and(|v| !matches!(v.as_str(), Some("skip-if-running" | "allow-parallel")))
            || item.get("failurePolicy").is_some_and(|v| {
                !matches!(v.as_str(), Some("record" | "retry" | "disable-schedule"))
            })
        {
            return None;
        }
        let steps = item["steps"].as_array_mut()?;
        for step in steps {
            if !identifier(&step["id"]) || !identifier(&step["actionId"]) {
                return None;
            }
            step.as_object_mut()?
                .retain(|k, _| matches!(k.as_str(), "id" | "actionId" | "type" | "endpoint"));
        }
        // The checksum identifies the full internal definition. Never forward
        // raw source paths, labels, conditions or action parameters.
        item.as_object_mut()?.retain(|k, _| {
            matches!(
                k.as_str(),
                "id" | "serviceId"
                    | "actionId"
                    | "scheduleId"
                    | "managedBy"
                    | "registryVersion"
                    | "enabled"
                    | "checksum"
                    | "cron"
                    | "timezone"
                    | "concurrencyPolicy"
                    | "failurePolicy"
                    | "steps"
                    | "tags"
            )
        });
    }
    (serde_json::to_vec(&result).ok()?.len() <= 1_048_576).then_some(result)
}
