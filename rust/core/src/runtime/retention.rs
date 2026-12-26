use super::*;
const ACTIVE: &str = "operator-operations-v1";
#[derive(Default)]
pub(super) struct Retention {
    keys: BTreeSet<String>,
}
impl Retention {
    pub(super) fn load(workspace: &Workspace, ids: &[String]) -> Result<Self> {
        Self::from_segments(ids, |id| workspace.read_receipts(id))
    }
    pub(super) fn from_segments(
        ids: &[String],
        read: impl Fn(&str) -> lasso_state::Result<Vec<u8>>,
    ) -> Result<Self> {
        let mut keys = BTreeSet::new();
        ensure!(ids.len() <= 128, "invalid archive index");
        for id in ids {
            let bytes = read(id)?;
            let rows: BTreeMap<String, V> = serde_json::from_slice(&bytes)?;
            ensure!(
                !rows.is_empty() && rows.len() <= 128,
                "invalid archive size"
            );
            for key in rows.into_keys() {
                ensure!(
                    key.len() == 64
                        && key.bytes().all(|c| c.is_ascii_hexdigit())
                        && keys.insert(key),
                    "invalid archived key"
                );
            }
        }
        Ok(Self { keys })
    }
}
impl Runtime {
    pub fn retired_operation(&self, key: &str) -> bool {
        self.retention.keys.contains(key)
    }
    /// Read from this generation under custody. The caller cannot choose a record
    /// to retire or supply a clock, replacement document or filesystem location.
    pub fn retire_expired_operations(&mut self) -> Result<usize> {
        ensure!(
            !self.blocked && self.workspace.generation()? == self.revision,
            "stale archive owner"
        );
        let Some(value) = self.workspace.read(ACTIVE)? else {
            return Ok(0);
        };
        let mut active: BTreeMap<String, V> = serde_json::from_value(value)?;
        ensure!(active.len() <= 128, "oversized operation ledger");
        let mut segment = BTreeMap::new();
        let now = chrono::Utc::now();
        let mut saved = self.saved.clone();
        for (key, record) in &active {
            ensure!(
                !self.retired_operation(key)
                    && key.len() == 64
                    && key.bytes().all(|c| c.is_ascii_hexdigit()),
                "invalid active key"
            );
            let op = &record["operation"];
            if !matches!(
                op["status"].as_str(),
                Some("succeeded" | "failed" | "cancelled")
            ) || op["status"] != op["outcome"]
            {
                continue;
            }
            let end = chrono::DateTime::parse_from_rfc3339(
                op["expiresAt"].as_str().context("missing expiry")?,
            )?;
            if end > now {
                continue;
            }
            if let Some(r) = saved.receipts.get(key) {
                if r.outcome.is_none() {
                    continue;
                }
                ensure!(
                    op["serviceId"] == r.service
                        && (op["actionId"] == format!("service_{}", r.action)
                            || (op["actionId"] == "queue_plan_execute"
                                && record["queue"]["action"] == r.action
                                && matches!(r.action.as_str(), "start" | "restart" | "configure"))),
                    "receipt mismatch"
                );
            }
            let paired = saved.receipts.remove(key);
            segment.insert(key.clone(), json!({"operator":record,"lifecycle":paired}));
        }
        if segment.is_empty() {
            return Ok(0);
        }
        ensure!(
            self.saved.retired_segments.len() < 128,
            "receipt archive full"
        );
        let id = self
            .workspace
            .stage_receipts(&serde_json::to_vec(&segment)?)?;
        for key in segment.keys() {
            active.remove(key);
        }
        saved.retired_segments.push(id);
        let result = self.workspace.commit(
            self.revision,
            vec![
                Change::put(KEY, serde_json::to_value(&saved)?),
                Change::put(ACTIVE, serde_json::to_value(active)?),
            ],
        );
        if result.is_err() {
            self.blocked = true;
        }
        self.revision = result?;
        self.saved = saved;
        self.retention.keys.extend(segment.keys().cloned());
        Ok(segment.len())
    }
}
