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
    let mut event = json!({"id":id,"correlationId":id,"relatedRevisionId":rev,"chainId":"native-runtime","source":"native-runtime","timestamp":row["at"],"actor":"native-owner","action":action,"subject":row["serviceId"],"serviceId":row["serviceId"],"outcome":outcome,"statusCode":if ok {200}else{409},"summary":format!("{action} {outcome}"),"reason":null});
    if action == "service.stdin.write" {
        // The native chain permits lowercase ASCII keys only. Keep the
        // public field spelling on the corresponding runtime receipt.
        let metadata = &row["metadata"];
        let mut fields = json!({"policy":metadata["policy"],"provider":metadata["provider"]});
        if ok {
            fields["bytelength"] = metadata["byteLength"].clone();
            fields["newlineappended"] = metadata["newlineAppended"].clone();
        }
        event["metadata"] = fields;
    }
    event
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
