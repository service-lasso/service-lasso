use super::*;
const SEGMENT: usize = 32;
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    sealed: Vec<String>,
    tail: Vec<String>,
    count: usize,
    head: Option<String>,
}
fn event(row: &V) -> V {
    let rev = row["revision"].as_u64().unwrap_or_default().to_string();
    let id = format!("native-effect-{rev}");
    let ok = row["ok"] == true;
    let outcome = if ok { "success" } else { "failure" };
    let action = row["action"].as_str().unwrap_or_default();
    json!({"id":id,"correlationId":id,"relatedRevisionId":rev,"chainId":"native-runtime","source":"native-runtime","timestamp":row["at"],"actor":"native-owner","action":action,"subject":row["serviceId"],"serviceId":row["serviceId"],"outcome":outcome,"statusCode":if ok {200}else{409},"summary":format!("{action} {outcome}"),"reason":null})
}
impl History {
    pub(super) fn verified(&self, w: &Workspace) -> Result<(String, Vec<V>)> {
        ensure!(
            self.count <= lasso_audit::MAX_EVENTS
                && self.sealed.len() == self.count / SEGMENT
                && self.tail.len() == self.count % SEGMENT,
            "invalid audit checkpoint"
        );
        let mut text = String::new();
        for digest in &self.sealed {
            let part = String::from_utf8(w.read_audit(digest)?)?;
            ensure!(
                part.lines().count() == SEGMENT
                    && part.ends_with('\n')
                    && text.len() + part.len() <= lasso_audit::MAX_BYTES,
                "invalid audit segment"
            );
            text.push_str(&part);
        }
        for line in &self.tail {
            ensure!(
                line.lines().count() == 1 && line.ends_with('\n'),
                "invalid audit tail"
            );
            text.push_str(line);
        }
        let rows = lasso_audit::verify_jsonl(&text)?;
        ensure!(
            rows.len() == self.count
                && rows.last().and_then(|r| r["eventHash"].as_str()) == self.head.as_deref(),
            "audit checkpoint mismatch"
        );
        Ok((text, rows))
    }
    pub(super) fn queue_room(&self, w: &Workspace) -> Result<bool> {
        let (text, rows) = self.verified(w)?;
        Ok(
            rows.len() + 2 <= lasso_audit::MAX_EVENTS
                && text.len() + 8192 <= lasso_audit::MAX_BYTES,
        )
    }
    pub(super) fn append(&mut self, w: &Workspace, row: &V) -> Result<()> {
        let (text, _) = self.verified(w)?;
        let plan = lasso_audit::plan_append(&text, event(row))?;
        self.tail.push(plan.line.context("duplicate audit effect")?);
        self.head = Some(
            plan.event["eventHash"]
                .as_str()
                .context("audit hash")?
                .to_owned(),
        );
        self.count += 1;
        if self.tail.len() == SEGMENT {
            self.sealed
                .push(w.stage_audit(self.tail.concat().as_bytes())?);
            self.tail.clear();
        }
        Ok(())
    }
}
fn validate_lifecycle_events(rows: &[V], generation: u64) -> Result<()> {
    for saved in rows {
        let revision = saved["relatedRevisionId"]
            .as_str()
            .context("revision")?
            .parse::<u64>()?;
        let action = saved["action"].as_str().context("action")?;
        let service = saved["serviceId"].as_str().context("service")?;
        let ok = saved["outcome"] == "success";
        let at = saved["timestamp"].as_str().context("timestamp")?;
        ensure!(
            revision < generation
                && !service.is_empty()
                && service.len() <= 256
                && service
                    .bytes()
                    .all(|v| v.is_ascii_alphanumeric() || b"@._-".contains(&v))
                && chrono::DateTime::parse_from_rfc3339(at).is_ok(),
            "invalid lifecycle event"
        );
        ensure!(
            matches!(
                action,
                "start" | "stop" | "restart" | "configure" | "install" | "update"
            ),
            "unknown lifecycle action"
        );
        let receipt =
            json!({"revision":revision,"ok":ok,"serviceId":service,"action":action,"at":at});
        let mut expected = event(&receipt);
        for key in ["sequence", "previousHash", "eventHash", "chainStatus"] {
            expected[key] = saved[key].clone();
        }
        ensure!(&expected == saved, "unexpected lifecycle fields");
    }
    Ok(())
}

impl Runtime {
    pub fn audit_ready(&self) -> Result<()> {
        ensure!(
            !self.blocked && self.workspace.generation()? == self.revision,
            "lost audit custody"
        );
        let (text, rows) = self.saved.history.verified(&self.workspace)?;
        ensure!(
            rows.len() < lasso_audit::MAX_EVENTS && text.len() + 4096 <= lasso_audit::MAX_BYTES,
            "audit full"
        );
        ensure!(
            serde_json::to_vec(&self.workspace.snapshot()?)?.len() + 4096
                <= lasso_state::MAX_NATIVE_BYTES,
            "audit reserve unavailable"
        );
        Ok(())
    }
    /// Return only events reproducible from the native lifecycle schema.
    /// A valid generic chain alone does not authorize arbitrary audit payloads.
    pub fn lifecycle_events(&self) -> Result<Vec<V>> {
        ensure!(
            !self.blocked && self.workspace.generation()? == self.revision,
            "lost audit custody"
        );
        let (_, rows) = self.saved.history.verified(&self.workspace)?;
        verify_recent(
            &self.saved.audit,
            rows[rows.len().saturating_sub(128)..].to_vec(),
            self.revision,
            false,
        )?;
        validate_lifecycle_events(&rows, self.revision)?;
        Ok(rows)
    }
    pub fn audit_projection(&self) -> Result<Vec<V>> {
        let (_, rows) = self.saved.history.verified(&self.workspace)?;
        let mut projected = Vec::new();
        for (i, row) in self.saved.audit.iter().rev().enumerate() {
            let verified = if let Some(saved) = rows.get(rows.len().wrapping_sub(i + 1)) {
                let expected = event(row);
                ensure!(
                    expected
                        .as_object()
                        .unwrap()
                        .iter()
                        .all(|(k, v)| saved[k] == *v),
                    "receipt changed"
                );
                true
            } else {
                false
            };
            projected.push(json!({"at":row["at"],"revision":row["revision"],"ok":row["ok"],"serviceId":row["serviceId"],"action":row["action"],"verified":verified}));
        }
        projected.reverse();
        Ok(projected)
    }
}

fn verify_recent(
    audit: &std::collections::VecDeque<V>,
    rows: Vec<V>,
    generation: u64,
    complete: bool,
) -> Result<()> {
    ensure!(
        audit.len() == rows.len().min(128) && (!complete || audit.len() == rows.len()),
        "recent evidence missing"
    );
    for (row, mut verified) in audit.iter().rev().zip(rows.into_iter().rev()) {
        let map = verified.as_object_mut().context("event")?;
        for key in ["sequence", "previousHash", "eventHash", "chainStatus"] {
            map.remove(key);
        }
        ensure!(
            row["ok"].is_boolean()
                && row["revision"].as_u64().is_some_and(|rev| rev < generation)
                && event(row) == verified,
            "recent event mismatch"
        );
    }
    Ok(())
}

#[test]
fn lifecycle_shape_rejects_unexpected_material() {
    let row = json!({"revision":1,"at":"2026-01-01T00:00:00.000Z","serviceId":"demo","ok":true,"action":"start"});
    let mut saved = event(&row);
    for k in ["sequence", "chainStatus", "eventHash", "previousHash"] {
        saved[k] = V::Null;
    }
    validate_lifecycle_events(&[saved.clone()], 2).unwrap();
    for (field, value) in [
        ("reason", "private"),
        ("subject", "/private"),
        ("action", "other"),
        ("summary", "private"),
        ("serviceId", "/private"),
    ] {
        let mut altered = saved.clone();
        altered[field] = json!(value);
        assert!(validate_lifecycle_events(&[altered], 2).is_err());
    }
    saved["metadata"] = json!({"input":"private"});
    assert!(validate_lifecycle_events(&[saved], 2).is_err());
}
