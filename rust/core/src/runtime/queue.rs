//! The operator queue is part of the strict lifecycle journal, never a second writer.
use super::*;
use chrono::{DateTime, SecondsFormat, Utc};
use regex::Regex;
use std::sync::LazyLock;
fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}
fn valid_time(t: &str) -> bool {
    t.len() <= 30 && t.ends_with('Z') && DateTime::parse_from_rfc3339(t).is_ok()
}
fn clean(text: &str) -> String {
    static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:[\w.-]*(?:password|passwd|secret|token|key|credential|cookie)[\w.-]*\s*[:=]\s*[^\s,;]+|bearer\s+\S+|(?:gh[pousr]_|xox[baprs]-)\S+|(?:[a-z]:[\\/]|/)[^\s,;]+)").unwrap()
    });
    SENSITIVE
        .replace_all(text, "[masked]")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn safe(s: &str, n: usize) -> bool {
    s.len() <= n && !s.chars().any(char::is_control) && clean(s) == s
}
fn row_id(key: &str) -> String {
    static INVALID: LazyLock<Regex> = LazyLock::new(|| Regex::new("[^a-z0-9_.:-]+").unwrap());
    let normalized = INVALID
        .replace_all(&key.to_lowercase(), "-")
        .trim_matches('-')
        .chars()
        .take(96)
        .collect::<String>();
    format!(
        "action-{}",
        if normalized.is_empty() {
            "unknown"
        } else {
            &normalized
        }
    )
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Source {
    #[serde(default = "manual")]
    kind: String,
    service_id: Option<String>,
    reference: Option<String>,
}
fn manual() -> String {
    "manual".into()
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    label: String,
    value: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    dedupe_key: String,
    severity: String,
    #[serde(default)]
    source: Source,
    title: String,
    summary: String,
    #[serde(default)]
    evidence: Vec<Evidence>,
    observed_at: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Item {
    id: String,
    dedupe_key: String,
    status: String,
    severity: String,
    source: Source,
    title: String,
    summary: String,
    evidence: Vec<Evidence>,
    created_at: String,
    updated_at: String,
    first_seen_at: String,
    last_seen_at: String,
    acknowledged_at: Option<String>,
    deferred_until: Option<String>,
    reopened_at: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Ack {
    item_id: String,
    acknowledged_at: String,
    actor: String,
    reason: String,
    previous_status: String,
    current_status: String,
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Queue {
    updated_at: String,
    items: Vec<Item>,
    acknowledgement_history: Vec<Ack>,
}
fn status(s: &str) -> bool {
    matches!(s, "open" | "acknowledged" | "deferred")
}
impl Item {
    fn valid(&self) -> bool {
        !self.dedupe_key.is_empty()
            && safe(&self.dedupe_key, 256)
            && self.id == row_id(&self.dedupe_key)
            && status(&self.status)
            && matches!(self.severity.as_str(), "info" | "warning" | "critical")
            && matches!(
                self.source.kind.as_str(),
                "update"
                    | "recovery"
                    | "diagnostic"
                    | "blocked_start"
                    | "failed_check"
                    | "config_drift"
                    | "manual"
            )
            && self.source.service_id.as_deref().is_none_or(|s| {
                let name = s.strip_prefix('@').unwrap_or(s);
                s.len() <= 128
                    && name
                        .as_bytes()
                        .first()
                        .is_some_and(u8::is_ascii_alphanumeric)
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            })
            && self
                .source
                .reference
                .as_deref()
                .is_none_or(|s| safe(s, 256))
            && !self.title.is_empty()
            && safe(&self.title, 256)
            && safe(&self.summary, 512)
            && self.evidence.len() <= 16
            && self
                .evidence
                .iter()
                .all(|e| safe(&e.label, 128) && safe(&e.value, 512))
            && [
                &self.created_at,
                &self.updated_at,
                &self.first_seen_at,
                &self.last_seen_at,
            ]
            .iter()
            .all(|t| valid_time(t))
            && [
                &self.acknowledged_at,
                &self.deferred_until,
                &self.reopened_at,
            ]
            .into_iter()
            .flatten()
            .all(|t| valid_time(t))
            && (self.status == "deferred") == self.deferred_until.is_some()
            && (self.status == "acknowledged") == self.acknowledged_at.is_some()
    }
    fn remediation(&self) -> Option<&'static str> {
        if self.status != "open"
            || self
                .source
                .service_id
                .as_deref()
                .is_none_or(|s| s == "@runtime")
        {
            return None;
        }
        match self.source.kind.as_str() {
            "blocked_start" => Some("service_start"),
            "recovery" | "failed_check" => Some("service_restart"),
            "update" => Some("update_check"),
            "config_drift" => Some("service_configure"),
            _ => None,
        }
    }
    fn row(&self) -> V {
        use sha2::{Digest, Sha256};
        let plan=self.remediation().map(|action|{
      let input=json!({"id":self.id,"dedupeKey":self.dedupe_key,"kind":self.source.kind,"serviceId":self.source.service_id,"updatedAt":self.updated_at,"remediation":action});
      let hash=format!("{:x}",Sha256::digest(input.to_string()));
      format!("queue-plan-{}-{}",action.replace('_',"-"),&hash[..32])
   });
        json!({"rowId":self.id,"serviceId":self.source.service_id.as_deref().unwrap_or("@runtime"),"kind":self.source.kind,"status":self.status,"severity":self.severity,"createdAt":self.created_at,"summary":self.summary,"planId":plan})
    }
}
impl Queue {
    pub(super) fn valid(&self) -> bool {
        valid_time(&self.updated_at)
            && self.items.len() <= 128
            && self.items.iter().all(Item::valid)
            && self
                .items
                .iter()
                .map(|v| &v.id)
                .collect::<BTreeSet<_>>()
                .len()
                == self.items.len()
            && self.acknowledgement_history.len() <= 128
            && self.acknowledgement_history.iter().all(|a| {
                a.actor == "native-owner"
                    && a.reason == "operator/v2"
                    && a.current_status == "acknowledged"
                    && status(&a.previous_status)
                    && valid_time(&a.acknowledged_at)
                    && self.items.iter().any(|r| r.id == a.item_id)
            })
    }
}
impl Runtime {
    fn check_queue(&self) -> Result<()> {
        self.validate_current()?;
        ensure!(
            !self.blocked && self.workspace.generation()? == self.revision,
            "queue ownership unavailable"
        );
        match std::fs::symlink_metadata(self.workspace_root.join(".state")) {
            Ok(m) => ensure!(m.is_dir() && !m.is_symlink(), "legacy root unavailable"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        ensure!(
            matches!(std::fs::symlink_metadata(self.workspace_root.join(".state/operator-actions.json")),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
            "legacy queue requires migration"
        );
        Ok(())
    }
    pub fn queue_admission(&self, id: &str) -> Result<()> {
        self.check_queue()?;
        self.audit_ready()?;
        let queue = self.saved.queue.as_ref().context("missing queue")?;
        ensure!(
            queue.acknowledgement_history.len() < 128
                && queue.items.iter().any(|i| i.id == id && i.status == "open"),
            "queue acknowledgement unavailable"
        );
        ensure!(self.saved.receipts.len() < 128, "receipt capacity");
        ensure!(
            self.saved.history.queue_room(&self.workspace)?,
            "audit capacity"
        );
        Ok(())
    }
    pub fn queue_rows(&self) -> Result<Vec<V>> {
        self.check_queue()?;
        let queue = self
            .saved
            .queue
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("queue not initialized"))?;
        Ok(queue.items.iter().map(Item::row).collect())
    }
    fn save_queue(&mut self, next: Queue, action: &str, id: &str) -> Result<()> {
        self.audit_ready()?;
        ensure!(next.valid(), "invalid queue");
        let mut candidate = self.saved.clone();
        candidate.queue = Some(next);
        let mut snap = self.workspace.snapshot()?;
        snap.documents
            .insert(KEY.into(), serde_json::to_value(&candidate)?);
        ensure!(
            serde_json::to_vec(&snap)?.len() + 16384 <= lasso_state::MAX_NATIVE_BYTES,
            "queue capacity"
        );
        let row =
            json!({"at":now(),"serviceId":id,"action":action,"ok":true,"revision":self.revision});
        candidate.history.append(&self.workspace, &row)?;
        if candidate.audit.len() >= 128 {
            candidate.audit.pop_front();
        }
        candidate.audit.push_back(row);
        self.saved = candidate;
        self.persist("queue_review", None)
    }
    pub fn record_queue(&mut self, body: &V) -> Result<(u16, V)> {
        self.check_queue()?;
        let bad = || Ok((400, json!({"error":"invalid_body"})));
        let Ok(mut input) = serde_json::from_value::<Input>(body.clone()) else {
            return bad();
        };
        if input.source.kind.is_empty() {
            input.source.kind = manual();
        }
        input.source.reference = input.source.reference.as_deref().map(clean);
        let key = clean(&input.dedupe_key);
        if key.contains("[masked]") {
            return bad();
        }
        let id = row_id(&key);
        let mut queue = self.saved.queue.clone().unwrap_or_default();
        let prior = queue.items.iter().find(|i| i.id == id);
        if prior.is_some_and(|i| i.dedupe_key != key) {
            return Ok((409, json!({"error":"identity_conflict"})));
        }
        let time = input.observed_at.unwrap_or_else(now);
        let created = prior
            .map(|i| i.created_at.clone())
            .unwrap_or_else(|| time.clone());
        let until = prior.and_then(|i| i.deferred_until.clone());
        let reopened = prior.and_then(|i| {
            if i.status == "acknowledged" {
                Some(time.clone())
            } else {
                i.reopened_at.clone()
            }
        });
        let item = Item {
            id: id.clone(),
            dedupe_key: key,
            severity: input.severity,
            status: if until.is_some() { "deferred" } else { "open" }.into(),
            source: input.source,
            title: clean(&input.title),
            summary: clean(&input.summary),
            evidence: input
                .evidence
                .into_iter()
                .map(|e| Evidence {
                    label: clean(&e.label),
                    value: clean(&e.value),
                })
                .collect(),
            created_at: created.clone(),
            updated_at: time.clone(),
            first_seen_at: created,
            last_seen_at: time.clone(),
            deferred_until: until,
            acknowledged_at: None,
            reopened_at: reopened,
        };
        if !item.valid() {
            return bad();
        }
        let service = item.source.service_id.clone();
        queue.items.retain(|i| i.id != id);
        queue.items.insert(0, item);
        queue.updated_at = time;
        self.save_queue(
            queue,
            "operator.action.record",
            service.as_deref().unwrap_or("@runtime"),
        )?;
        Ok((200, json!({"queue":self.saved.queue})))
    }
    pub fn review_queue(&mut self, id: &str, until: Option<&str>) -> Result<()> {
        self.check_queue()?;
        let mut queue = self
            .saved
            .queue
            .clone()
            .ok_or_else(|| anyhow::anyhow!("missing queue"))?;
        let item = queue
            .items
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| anyhow::anyhow!("missing row"))?;
        let time = now();
        let action = if let Some(until) = until {
            let delta = DateTime::parse_from_rfc3339(until)?.signed_duration_since(Utc::now());
            ensure!(
                valid_time(until)
                    && delta > chrono::Duration::zero()
                    && delta <= chrono::Duration::days(366),
                "invalid deadline"
            );
            item.status = "deferred".into();
            item.deferred_until = Some(until.into());
            item.acknowledged_at = None;
            "operator.action.defer"
        } else {
            queue.acknowledgement_history.push(Ack {
                item_id: id.to_owned(),
                acknowledged_at: time.clone(),
                actor: "native-owner".into(),
                reason: "operator/v2".into(),
                previous_status: item.status.clone(),
                current_status: "acknowledged".into(),
            });
            item.status = "acknowledged".into();
            item.acknowledged_at = Some(time.clone());
            item.deferred_until = None;
            "operator.action.acknowledge"
        };
        item.updated_at = time.clone();
        queue.updated_at = time;
        let service = item.source.service_id.clone();
        self.save_queue(queue, action, service.as_deref().unwrap_or("@runtime"))
    }
}
