mod stopped_actions;
use super::*;
pub use stopped_actions::verified_stopped_actions;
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
        self.read_verified(|id| w.read_audit(id))
    }
    fn read_verified(
        &self,
        read: impl Fn(&str) -> lasso_state::Result<Vec<u8>>,
    ) -> Result<(String, Vec<V>)> {
        ensure!(
            self.count <= lasso_audit::MAX_EVENTS
                && self.sealed.len() == self.count / SEGMENT
                && self.tail.len() == self.count % SEGMENT,
            "invalid audit checkpoint"
        );
        let mut text = String::new();
        for digest in &self.sealed {
            let part = String::from_utf8(read(digest)?)?;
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
        let mut receipt =
            json!({"revision":revision,"ok":ok,"serviceId":service,"action":action,"at":at});
        if action == "service.stdin.write" {
            let m = &saved["metadata"];
            receipt["metadata"] = if ok {
                json!({"policy":"allowed","provider":"direct","byteLength":m["bytelength"].as_u64().context("length")?,"newlineAppended":m["newlineappended"].as_bool().context("newline")?})
            } else if m["policy"] == "denied" {
                json!({"policy":"denied","provider":"direct"})
            } else {
                json!({"policy":"unavailable","provider":null})
            };
        } else {
            ensure!(
                matches!(
                    action,
                    "start" | "stop" | "restart" | "configure" | "install" | "update"
                ) || review_audit::committed(action, saved["outcome"].as_str().unwrap_or_default()),
                "unknown lifecycle action"
            );
        }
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

/// Verification of existing committed facts only. No runtime or recovery.
pub fn inspect_stopped_history(
    snapshot: &lasso_state::Snapshot,
    files: lasso_state::CommittedFiles<'_>,
) -> Result<()> {
    let docs = &snapshot.documents;
    let raw = docs.get(KEY).context("missing lifecycle")?;
    let saved: Saved = serde_json::from_value(raw.clone())?;
    let (_, rows) = saved.history.read_verified(|id| files.audit(id))?;
    verify_recent(&saved.audit, rows, snapshot.generation, false)?;
    retention::Retention::from_segments(&saved.retired_segments, |id| files.receipts(id))?;
    let counts = docs.get(inbox::KEY);
    let details = docs.get(inbox::DETAILS);
    match saved.inbox_epoch.as_deref() {
        None => ensure!(
            raw.get("inbox_epoch").is_none() && counts.is_none() && details.is_none(),
            "orphan inbox"
        ),
        Some(inbox::EPOCH) => {
            let source = inbox::Source::from_documents(counts.cloned(), details.cloned())?;
            ensure!(
                source.available() && source.records()? == (counts.cloned(), details.cloned()),
                "unavailable inbox"
            );
        }
        _ => anyhow::bail!("unknown inbox"),
    }
    Ok(())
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

/// A previous-reader export cannot treat the bounded recent window as the
/// complete sequence. Read the accepted snapshot through the existing lease.
pub fn verify_complete_history(
    workspace: &Workspace,
    expected: &lasso_state::Snapshot,
) -> Result<()> {
    let snapshot = workspace.snapshot()?;
    ensure!(&snapshot == expected, "history snapshot changed");
    let raw = snapshot.documents.get(KEY).context("missing lifecycle")?;
    let saved: Saved = serde_json::from_value(raw.clone())?;
    let (_, rows) = saved.history.verified(workspace)?;
    verify_recent(&saved.audit, rows, snapshot.generation, true)
}

#[cfg(test)]
mod return_tests {
    use super::*;

    #[test]
    fn migration_refuses_partial_recent_windows_and_altered_rows() {
        let mut audit = std::collections::VecDeque::new();
        for revision in 1..=129 {
            audit.push_back(json!({"at":"2026-01-01T00:00:00.000Z","serviceId":"demo",
                "revision":revision,"action":"start","ok":true}));
        }
        let rows: Vec<_> = audit.iter().map(event).collect();
        audit.pop_front();
        verify_recent(&audit, rows.clone(), 130, false).unwrap();
        assert!(verify_recent(&audit, rows.clone(), 130, true).is_err());
        let exact = rows[1..].to_vec();
        verify_recent(&audit, exact.clone(), 130, true).unwrap();
        audit[2]["action"] = json!("restart");
        assert!(verify_recent(&audit, exact, 130, true).is_err());
    }
}

#[test]
fn lifecycle_shape_rejects_unexpected_material() {
    let row = json!({"revision":1,"at":"2026-01-01T00:00:00.000Z","serviceId":"demo","ok":true,"action":"service.stdin.write","metadata":{"policy":"allowed","provider":"direct","byteLength":3,"newlineAppended":false}});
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
    saved["metadata"]["input"] = json!("private");
    assert!(validate_lifecycle_events(&[saved], 2).is_err());
}

/// Public lifecycle history omits private Inbox row identifiers. Once a
/// review is outside the recent receipts, its row cannot be reconstructed.
fn review_window(events: &[V], retained: usize) -> Result<()> {
    let older = events
        .len()
        .checked_sub(retained)
        .context("missing audit evidence")?;
    ensure!(
        !events[..older].iter().any(|event| matches!(
            event["action"].as_str(),
            Some("operator.inbox.mark_read" | "operator.inbox.set_visibility")
        )),
        "review receipt no longer retained"
    );
    Ok(())
}
impl Runtime {
    pub(super) fn verify_inbox_reviews(&self) -> Result<()> {
        let (_, events) = self.saved.history.verified(&self.workspace)?;
        review_window(&events, self.saved.audit.len())?;
        verify_recent(&self.saved.audit, events, self.revision, false)
    }
}
#[test]
fn missing_review_window_never_guesses_unhidden_time() {
    let closed = json!({"action":"operator.inbox.set_visibility"});
    let other = json!({"action":"stop"});
    assert!(review_window(&[closed.clone(), other.clone()], 1).is_err());
    assert!(review_window(&[other, closed], 1).is_ok());
    assert!(review_window(&[], 1).is_err());
}

#[test]
fn operator_reviews_require_exact_successful_public_events() {
    for action in [
        review_audit::READ,
        review_audit::VISIBILITY,
        review_audit::RECORD,
        review_audit::DEFER,
        review_audit::ACKNOWLEDGE,
    ] {
        let mut row = json!({"revision":1,"at":"2026-01-01T00:00:00.000Z","serviceId":"demo","ok":true,"action":action});
        let make = |row: &V| {
            let mut saved = event(row);
            for field in ["sequence", "previousHash", "eventHash", "chainStatus"] {
                saved[field] = V::Null;
            }
            saved
        };
        let saved = make(&row);
        validate_lifecycle_events(std::slice::from_ref(&saved), 2).unwrap();
        for field in ["metadata", "summary", "key", "action"] {
            let mut altered = saved.clone();
            altered[field] = json!("private");
            assert!(validate_lifecycle_events(&[altered], 2).is_err());
        }
        row["ok"] = json!(false);
        assert!(validate_lifecycle_events(&[make(&row)], 2).is_err());
    }
}
