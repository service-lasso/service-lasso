mod operator;
use super::*;
use sha2::{Digest, Sha256};
const DOC: &str = "service-metadata-v1";
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    services: BTreeMap<String, V>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    stamps: BTreeMap<String, u64>,
    receipts: BTreeMap<String, (String, V)>,
    changes: std::collections::VecDeque<V>,
}
fn defaults() -> V {
    json!({"favorite":false,"dependencyGraphPosition":null})
}
fn valid(meta: &V) -> bool {
    meta.as_object()
        .is_some_and(|o| o.len() == 2 && o.contains_key("dependencyGraphPosition"))
        && meta["favorite"].is_boolean()
        && position(&meta["dependencyGraphPosition"])
}
fn position(p: &V) -> bool {
    p.is_null()
        || (p.as_object().is_some_and(|o| o.len() == 2)
            && ["x", "y"]
                .iter()
                .all(|k| p[k].as_f64().is_some_and(f64::is_finite)))
}
impl Runtime {
    fn metadata_ledger(&self) -> Result<Ledger> {
        let mut ledger: Ledger = match self.workspace.read(DOC)? {
            Some(v) => serde_json::from_value(v)?,
            None => Ledger::default(),
        };
        ensure!(
            ledger.services.values().all(valid)
                && ledger
                    .stamps
                    .iter()
                    .all(|(id, stamp)| ledger.services.contains_key(id) && *stamp <= self.revision)
                && ledger.receipts.len() <= 128
                && ledger.changes.len() <= 128,
            "invalid service metadata"
        );
        if let Some(import) = self.workspace.read("service-meta")? {
            ensure!(
                valid(&import)
                    && self.workspace.read("migration-backup")?.is_some()
                    && self.inventory.services.len() == 1
                    && self.inventory.services.contains_key("migration-demo"),
                "unbound imported metadata"
            );
            ledger
                .services
                .entry("migration-demo".into())
                .or_insert(import);
        }
        Ok(ledger)
    }
    pub fn service_metadata(&self) -> Result<V> {
        let ledger = self.metadata_ledger()?;
        let mut rows = Vec::new();
        for id in self.inventory.services.keys() {
            let mut row = ledger.services.get(id).cloned().unwrap_or_else(defaults);
            row["id"] = json!(id);
            rows.push(row);
        }
        Ok(json!({"services":rows}))
    }
    pub fn patch_metadata(
        &mut self,
        revision: u64,
        id: &str,
        body: &V,
        key: Option<&str>,
    ) -> Result<(u16, V)> {
        ensure!(
            !self.blocked && self.revision == revision,
            "stale generation"
        );
        self.validate_current()?;
        if !self.inventory.services.contains_key(id) {
            return Ok((404, json!({"error":"unknown_service"})));
        }
        let bad = || Ok((400, json!({"error":"invalid_body"})));
        let Some(o) = body.as_object() else {
            return bad();
        };
        if !o.keys().all(|k| {
            matches!(
                k.as_str(),
                "favorite" | "dependencyGraphPosition" | "actor" | "reason" | "expectedRevision"
            )
        }) || (!o.contains_key("favorite") && !o.contains_key("dependencyGraphPosition"))
            || o.get("favorite").is_some_and(|v| !v.is_boolean())
            || !position(&body["dependencyGraphPosition"])
            || ["actor", "reason"]
                .iter()
                .any(|k| o.get(*k).is_some_and(|v| !v.is_string() && !v.is_null()))
            || key.is_some_and(|k| k.len() != 64 || !k.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return bad();
        }
        let mut ledger = self.metadata_ledger()?;
        let fingerprint = format!("{:x}", Sha256::digest(serde_json::to_vec(&(id, body))?));
        if let Some((prior, result)) = key.and_then(|k| ledger.receipts.get(k)) {
            return Ok(if prior == &fingerprint {
                (200, result.clone())
            } else {
                (409, json!({"error":"idempotency_conflict"}))
            });
        }
        if o.get("expectedRevision")
            .is_some_and(|v| v.as_u64() != Some(revision))
        {
            return Ok((409, json!({"error":"revision_conflict"})));
        }
        if key.is_some() && ledger.receipts.len() >= 128 {
            return Ok((409, json!({"error":"operation_capacity"})));
        }
        let meta = ledger.services.entry(id.into()).or_insert_with(defaults);
        let before = meta.clone();
        let mut fields = vec![];
        for field in ["favorite", "dependencyGraphPosition"] {
            if let Some(value) = o.get(field) {
                meta[field] = value.clone();
                fields.push(field);
            }
        }
        if *meta != before {
            ledger.stamps.insert(
                id.to_owned(),
                revision
                    .checked_add(1)
                    .ok_or_else(|| anyhow::anyhow!("metadata generation exhausted"))?,
            );
        }
        let result = json!({"serviceId":id,"meta":meta});
        if let Some(key) = key {
            ledger
                .receipts
                .insert(key.into(), (fingerprint, result.clone()));
        }
        if ledger.changes.len() == 128 {
            ledger.changes.pop_front();
        }
        ledger.changes.push_back(json!({"serviceId":id,"action":"service_meta_updated","actor":"native-owner","fields":fields,"revision":revision,"at":chrono::Utc::now().to_rfc3339()}));
        let value = serde_json::to_value(ledger)?;
        let mut snapshot = self.workspace.snapshot()?;
        snapshot.documents.insert(DOC.into(), value.clone());
        if snapshot.documents.len() > 128
            || serde_json::to_vec(&snapshot)?.len() + 8192 > lasso_state::MAX_NATIVE_BYTES
        {
            return Ok((409, json!({"error":"operation_capacity"})));
        }
        let commit = self
            .workspace
            .commit(revision, vec![Change::put(DOC, value)]);
        if commit.is_err() {
            self.blocked = true;
        }
        self.revision = commit?;
        Ok((200, result))
    }
}
