//! Immutable projections. An opaque page ID is not authorization to execute.
use super::*;
use chrono::DateTime;
use std::collections::VecDeque;
fn bad() -> Reply {
    reject(400, "invalid_request")
}
fn stale() -> Reply {
    reject(409, "revision_conflict")
}
fn unavailable() -> Reply {
    reject(503, "source_unavailable")
}
fn digest(value: &impl Serialize) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(value).expect("closed queue projection"))
    )
}
#[derive(Clone, Serialize, PartialEq)]
struct Binding {
    actor: String,
    catalog: String,
    query: Vec<(String, String)>,
}
impl Binding {
    fn value(&self, k: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(name, _)| name == k)
            .map(|(_, v)| v.as_str())
    }
    fn status(&self) -> &str {
        self.value("status").unwrap_or("open")
    }
    fn rows(&self, rt: &Runtime) -> Result<Vec<V>> {
        let mut rows = rt.queue_rows()?;
        rows.retain(|r| {
            (self.status() == "all" || r["status"] == self.status())
                && self
                    .value("serviceId")
                    .is_none_or(|s| s.is_empty() || (r["serviceId"] == s && s != "@runtime"))
        });
        rows.sort_by(|a, b| {
            b["createdAt"]
                .as_str()
                .cmp(&a["createdAt"].as_str())
                .then(a["rowId"].as_str().cmp(&b["rowId"].as_str()))
        });
        Ok(rows)
    }
    fn revision(&self, owner: &str, rows: &[V]) -> String {
        format!("projection-{}", digest(&(owner, "queue", self, rows)))
    }
}
struct Page {
    binding: Binding,
    revision: String,
    deadline: Instant,
    expires: String,
    encoded: Box<[u8]>,
    length: usize,
}
impl Page {
    fn cursor(&self, i: usize) -> String {
        format!("cursor-{}", digest(&(&self.revision, &self.expires, i)))
    }
    fn read(&self, q: &Query, start: usize, limit: usize) -> Reply {
        let Ok(rows) = serde_json::from_slice::<Vec<V>>(&self.encoded) else {
            return unavailable();
        };
        let end = self.length.min(start + limit);
        let next = (end < self.length).then(|| self.cursor(end));
        envelope(
            q,
            json!({"snapshotId":self.revision,"sourceRevision":self.revision,"expiresAt":self.expires,"rows":rows[start..end],"nextCursor":next,"truncated":false}),
        )
    }
    fn live(&self) -> bool {
        self.deadline > Instant::now() && self.expires > stamp(0)
    }
}
pub(super) struct Pages {
    owner: String,
    cache: VecDeque<Page>,
}
impl Pages {
    pub(super) fn new() -> Result<Self> {
        Ok(Self {
            owner: nonce()?,
            cache: VecDeque::new(),
        })
    }
    fn get(&mut self, rt: &Runtime, q: &Query) -> Reply {
        let mut binding = Binding {
            actor: q.binding.clone(),
            catalog: q.digest.clone(),
            query: vec![],
        };
        let mut cursor = None;
        for (k, v) in url::form_urlencoded::parse(
            q.target
                .split_once('?')
                .map(|(_, s)| s)
                .unwrap_or_default()
                .as_bytes(),
        ) {
            if k == "cursor" {
                if cursor.replace(v.into_owned()).is_some() {
                    return bad();
                }
            } else if !matches!(&*k, "limit" | "status" | "serviceId" | "filter" | "action")
                || binding.value(&k).is_some()
            {
                return bad();
            } else {
                binding.query.push((k.into_owned(), v.into_owned()));
            }
        }
        let Ok(limit @ 1..=25) = binding.value("limit").unwrap_or("25").parse::<usize>() else {
            return bad();
        };
        if !matches!(
            binding.status(),
            "open" | "all" | "acknowledged" | "deferred"
        ) {
            return bad();
        }
        let Ok(rows) = binding.rows(rt) else {
            return unavailable();
        };
        if let Some(cursor) = cursor {
            if cursor.len() != 71 || !cursor.starts_with("cursor-") {
                return bad();
            }
            for page in self.cache.iter().filter(|p| p.binding == binding) {
                if let Some(i) = (limit..page.length)
                    .step_by(limit)
                    .find(|i| page.cursor(*i) == cursor)
                {
                    return page.read(q, i, limit);
                }
            }
            return reject(409, "binding_stale");
        }
        let revision = binding.revision(&self.owner, &rows);
        if let Some(p) = self.cache.iter().find(|p| p.revision == revision) {
            return p.read(q, 0, limit);
        }
        let encoded = serde_json::to_vec(&rows).unwrap().into_boxed_slice();
        if encoded.len() > 262144 {
            return unavailable();
        }
        while self.cache.len() >= 128
            || self.cache.iter().map(|p| p.encoded.len()).sum::<usize>() + encoded.len()
                > 4 * 1024 * 1024
        {
            self.cache.pop_front();
        }
        let page = Page {
            binding,
            revision,
            encoded,
            length: rows.len(),
            deadline: Instant::now() + Duration::from_secs(60),
            expires: stamp(60),
        };
        let reply = page.read(q, 0, limit);
        self.cache.push_back(page);
        reply
    }
    fn resolve(
        &self,
        rt: &Runtime,
        q: &Query,
        id: &str,
        revision: &str,
    ) -> std::result::Result<(&Page, V), Reply> {
        let Some(page) = self.cache.iter().find(|p| {
            p.revision == revision
                && p.binding.actor == q.binding
                && p.binding.catalog == q.digest
                && p.live()
        }) else {
            return Err(stale());
        };
        let rows = page.binding.rows(rt).map_err(|_| unavailable())?;
        if page.binding.revision(&self.owner, &rows) != revision {
            return Err(stale());
        }
        let row = rows
            .into_iter()
            .find(|r| r["rowId"] == id)
            .ok_or_else(|| reject(404, "not_found"))?;
        Ok((page, row))
    }
}
fn deferred(raw: &str) -> Option<String> {
    if !raw.ends_with('Z')
        || !matches!(raw.len(), 20 | 22..=24)
        || raw.as_bytes().get(10) != Some(&b'T')
    {
        return None;
    }
    let dt = DateTime::parse_from_rfc3339(raw).ok()?;
    let delta = dt.signed_duration_since(Utc::now());
    (delta > TimeDelta::zero() && delta <= TimeDelta::days(366))
        .then(|| dt.to_rfc3339_opts(SecondsFormat::Millis, true))
}

#[derive(Clone)]
pub(super) struct Intent {
    row: V,
    action: &'static str,
}
fn eligible(rt: &Runtime, q: &Query, row: &V) -> Option<(&'static str, &'static str)> {
    let id = row["serviceId"].as_str()?;
    if row["status"] != "open"
        || !row["planId"].is_string()
        || !rt.inventory.services.contains_key(id)
    {
        return None;
    }
    rt.queue_admission(row["rowId"].as_str()?).ok()?;
    if rt.inventory.services[id]["role"] == "provider"
        && matches!(
            row["kind"].as_str(),
            Some("blocked_start" | "recovery" | "failed_check")
        )
    {
        return None;
    }
    match row["kind"].as_str()? {
        "blocked_start" if !rt.running(id) && rt.inventory.order(id).ok()? == [id] => {
            Some(("start", "start_runtime"))
        }
        "recovery" | "failed_check" if rt.running(id) && rt.inventory.order(id).ok()? == [id] => {
            Some(("restart", "restart_runtime"))
        }
        "config_drift" if lasso_api::operator::can_configure(q, id) => {
            Some(("configure", "materialize_config"))
        }
        "update" if rt.release_plan(id, ReleaseAction::Check).is_ok() => {
            Some(("update_check", "check_update"))
        }
        _ => None,
    }
}
impl Operations {
    pub fn queue(&mut self, rt: &mut Runtime, q: &Query) -> Result<Reply> {
        ensure!(q.revision == rt.revision(), "stale queue");
        self.queue_pages.cache.retain(Page::live);
        self.plans.retain(|_, p| {
            p.deadline > Instant::now() && p.epoch == q.epoch && p.revision == q.revision
        });
        let path = q.target.split('?').next().unwrap_or_default();
        if path == "/api/operator/v2/queue" && q.method == "GET" {
            return Ok(self.queue_pages.get(rt, q));
        }
        if q.role != lasso_api::Role::Admin || q.target.contains('?') {
            return Ok(reject(403, "permission_denied"));
        }
        if let Some(tail) = path.strip_prefix("/api/operator/v2/operations/") {
            let (id, op) = match (tail.strip_suffix("/cancel"), q.method.as_str()) {
                (Some(id), "POST") if q.body == json!({}) => (id, "cancel"),
                (None, "GET") => (tail, "read"),
                _ => return Ok(bad()),
            };
            return self.handle(rt, q, id, op);
        }
        if q.method != "POST" {
            return Ok(bad());
        }
        if let Some(raw) = path
            .strip_prefix("/api/operator/v2/services/")
            .and_then(|s| s.strip_suffix("/execute"))
        {
            let id = raw.replace("%40", "@");
            if !q.body["planId"]
                .as_str()
                .is_some_and(|s| s.starts_with("queue-plan-"))
                || id.contains('/')
            {
                return Ok(bad());
            }
            return self.execute(rt, q, &id);
        }
        if path == "/api/operator/actions/record" {
            return Ok(rt.record_queue(&q.body).unwrap_or_else(|_| unavailable()));
        }
        let Some((id, op)) = path
            .strip_prefix("/api/operator/v2/queue/")
            .and_then(|s| s.split_once('/'))
        else {
            return Ok(bad());
        };
        let Some(revision) = q.body["expectedRevision"].as_str() else {
            return Ok(bad());
        };
        if !q
            .body
            .as_object()
            .is_some_and(|o| o.len() == if op == "defer" { 2 } else { 1 })
        {
            return Ok(bad());
        }
        let until = match op {
            "acknowledge" | "preview" => None,
            "defer" => {
                let Some(raw) = q.body["deferredUntil"].as_str() else {
                    return Ok(bad());
                };
                let Some(value) = deferred(raw) else {
                    return Ok(reject(422, "validation_failed"));
                };
                Some(value)
            }
            _ => return Ok(bad()),
        };
        let (page, row) = match self.queue_pages.resolve(rt, q, id, revision) {
            Ok(v) => v,
            Err(reply) => return Ok(reply),
        };
        if self.records.values().any(|r| {
            r.queue.as_ref().is_some_and(|receipt| receipt.row == id)
                && r.operation["status"] == "unknown_after_crash"
        }) {
            return Ok(reject(409, "reconciliation_required"));
        }
        if op == "preview" {
            let Some((action, effect)) = eligible(rt, q, &row) else {
                return Ok(reject(409, "dependency_blocked"));
            };
            if self.plans.len() >= 64 {
                return Ok(reject(429, "preview_limit"));
            }
            let plan = format!("queue-plan-{}", nonce()?);
            let expires = &page.expires;
            let preview = json!({"planId":plan,"serviceId":row["serviceId"],"actionId":"queue_plan_execute","definitionRevision":q.digest,"expectedRevision":revision,"generation":q.revision.to_string(),"modelEpoch":q.epoch.to_string(),"targets":[row["serviceId"]],"effects":[effect,"acknowledge_queue"],"availability":available(),"confirmation":{"required":true,"id":nonce()?,"phraseKey":format!("confirm queue-plan-execute {}",nonce()?),"expiresAt":expires},"expiresAt":expires});
            self.plans.insert(
                plan,
                Plan {
                    command: None,
                    patch: None,
                    queue: Some(Intent { row, action }),
                    force: false,
                    setup: None,
                    deadline: page.deadline,
                    binding: q.binding.clone(),
                    revision: q.revision,
                    epoch: q.epoch,
                    preview: preview.clone(),
                },
            );
            return Ok(envelope(q, preview));
        }
        if !page.live() {
            return Ok(stale());
        }
        if rt.review_queue(id, until.as_deref()).is_err() {
            return Ok(unavailable());
        }
        let rows = page.binding.rows(rt)?;
        let revision = page.binding.revision(&self.queue_pages.owner, &rows);
        Ok(envelope(
            q,
            json!({"rowId":id,"status":if until.is_some(){"deferred"}else{"acknowledged"},"sourceRevision":revision}),
        ))
    }
}
impl Intent {
    pub(super) fn validate(&self, pages: &Pages, rt: &Runtime, q: &Query) -> bool {
        let Some(id) = self.row["rowId"].as_str() else {
            return false;
        };
        let Some(rev) = q.body["expectedRevision"].as_str() else {
            return false;
        };
        pages.resolve(rt, q, id, rev).is_ok_and(|(page, row)| {
            row == self.row
                && eligible(rt, q, &row).is_some_and(|(a, _)| a == self.action)
                && page.live()
        })
    }
    pub(super) fn run(&self, rt: &mut Runtime, key: &str) -> &'static str {
        let id = self.row["serviceId"].as_str().unwrap();
        let outcome = if self.action == "update_check" {
            rt.apply_release(rt.revision(), id, ReleaseAction::Check, false)
                .is_ok()
        } else {
            rt.execute_once(
                Request {
                    action: self.action.into(),
                    service_id: Some(id.into()),
                    generation: Some(rt.revision()),
                    offline: true,
                },
                key,
            )
            .is_ok()
        };
        if !outcome {
            return "failed";
        }
        if rt
            .review_queue(self.row["rowId"].as_str().unwrap(), None)
            .is_err()
        {
            return "unknown_after_crash";
        }
        "succeeded"
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    action: String,
    row: String,
    plan: String,
    projection: String,
}
impl Receipt {
    pub(super) fn valid(&self) -> bool {
        let prefix = match self.action.as_str() {
            "start" => "service-start",
            "restart" => "service-restart",
            "configure" => "service-configure",
            "update_check" => "update-check",
            _ => return false,
        };
        self.projection
            .strip_prefix("projection-")
            .is_some_and(|v| hex(v, 64))
            && self
                .plan
                .strip_prefix(&format!("queue-plan-{prefix}-"))
                .is_some_and(|v| hex(v, 32))
            && self.row.starts_with("action-")
            && self.row.len() <= 103
            && self
                .row
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
    }
}
impl Intent {
    pub(super) fn receipt(&self, revision: &V) -> Receipt {
        Receipt {
            action: self.action.into(),
            row: self.row["rowId"].as_str().unwrap().into(),
            plan: self.row["planId"].as_str().unwrap().into(),
            projection: revision.as_str().unwrap().into(),
        }
    }
}

#[test]
fn review_expiry_uses_both_clocks_and_rejects_stale_defer() {
    let mut page = Page {
        binding: Binding {
            actor: "test".into(),
            catalog: "test".into(),
            query: vec![],
        },
        revision: "test".into(),
        deadline: Instant::now(),
        expires: stamp(60),
        length: 0,
        encoded: Box::new(*b"[]"),
    };
    assert!(!page.live());
    page.deadline = Instant::now() + Duration::from_secs(60);
    page.expires = stamp(-1);
    assert!(!page.live());
    assert!(deferred(&stamp(-1)).is_none());
    assert!(deferred(&stamp(367 * 86400)).is_none());
    assert!(deferred(&stamp(600)).is_some());
}
