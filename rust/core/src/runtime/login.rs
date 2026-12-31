use super::*;
use std::collections::VecDeque;

const BLOCK: usize = 16;

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Journal {
    retired_accepted: u64,
    retired_denied: u64,
    accepted: u64,
    denied: u64,
    blocks: VecDeque<Vec<String>>,
}

fn event(n: u64, accepted: bool, time: &V) -> V {
    let id = format!("native-login-{n}");
    json!({"id":id,"correlationId":id,"relatedRevisionId":null,
        "chainId":format!("native-login-{}",(n-1)/BLOCK as u64),
        "timestamp":time,"source":"runtime-api","method":"POST",
        "routeTemplate":"/api/runtime/auth/local","metadata":{"method":"token"},
        "actor":if accepted {"local-operator"}else{"unauthenticated"},
        "action":if accepted {"auth.local.accepted"}else{"auth.local.denied"},
        "statusCode":if accepted {200}else{401},
        "outcome":if accepted {"success"}else{"failure"},
        "reason":if accepted {"local_auth_accepted"}else{"local_auth_rejected"},
        "summary":if accepted {"Local operator authentication succeeded."}else{"Local operator authentication was rejected."}})
}

impl Journal {
    pub(super) fn validate(&self) -> Result<()> {
        let (mut yes, mut no) = (self.retired_accepted, self.retired_denied);
        let mut seq = yes.checked_add(no).context("invalid login counters")?;
        ensure!(
            seq.is_multiple_of(BLOCK as u64)
                && (1..=2).contains(&self.blocks.len())
                && (seq == 0 || self.blocks.len() == 2),
            "invalid login bounds"
        );
        for (index, block) in self.blocks.iter().enumerate() {
            ensure!(
                (1..=BLOCK).contains(&block.len())
                    && (index + 1 == self.blocks.len() || block.len() == BLOCK),
                "invalid login block"
            );
            let rows = lasso_audit::verify_jsonl(&block.concat())?;
            ensure!(rows.len() == block.len(), "invalid login lines");
            for (mut row, line) in rows.into_iter().zip(block) {
                seq = seq.checked_add(1).context("invalid login sequence")?;
                let accepted = row["statusCode"] == 200;
                if accepted {
                    yes += 1
                } else {
                    no += 1
                }
                ensure!(&format!("{row}\n") == line, "invalid login encoding");
                for key in ["sequence", "previousHash", "eventHash", "chainStatus"] {
                    row.as_object_mut()
                        .context("invalid login row")?
                        .remove(key);
                }
                ensure!(
                    row == event(seq, accepted, &row["timestamp"]),
                    "invalid login event"
                );
            }
        }
        ensure!(
            (yes, no) == (self.accepted, self.denied),
            "invalid login totals"
        );
        Ok(())
    }

    fn append(&mut self, accepted: bool) -> Result<()> {
        let n = self
            .accepted
            .checked_add(self.denied)
            .and_then(|v| v.checked_add(1))
            .context("login journal exhausted")?;
        if self.blocks.back().is_none_or(|b| b.len() == BLOCK) {
            if self.blocks.len() == 2 {
                let old = self.blocks.pop_front().context("missing block")?;
                for row in lasso_audit::verify_jsonl(&old.concat())? {
                    if row["statusCode"] == 200 {
                        self.retired_accepted += 1
                    } else {
                        self.retired_denied += 1
                    }
                }
            }
            self.blocks.push_back(Vec::new());
        }
        let block = self.blocks.back_mut().context("missing login block")?;
        let stamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let plan =
            lasso_audit::plan_append(&block.concat(), event(n, accepted, &V::String(stamp)))?;
        block.push(plan.line.context("duplicate login event")?);
        if accepted {
            self.accepted += 1
        } else {
            self.denied += 1
        }
        self.validate()
    }
}

impl Runtime {
    pub fn record_login(&mut self, accepted: bool) -> Result<()> {
        ensure!(!self.blocked, "reopen required");
        let mut snapshot = self.workspace.snapshot()?;
        ensure!(snapshot.generation == self.revision, "lost login custody");
        let mut next = self.saved.clone();
        next.login_audit
            .get_or_insert_with(Journal::default)
            .append(accepted)?;
        snapshot.generation = u64::MAX;
        snapshot
            .documents
            .insert(KEY.into(), serde_json::to_value(&next)?);
        ensure!(
            snapshot.documents.len() <= 128
                && serde_json::to_vec(&snapshot)?.len() + 16384 <= lasso_state::MAX_NATIVE_BYTES,
            "login audit capacity"
        );
        let prior = std::mem::replace(&mut self.saved, next);
        if let Err(err) = self.persist(&prior.phase, prior.pending.as_deref()) {
            self.saved = prior;
            return Err(err);
        }
        Ok(())
    }
}

#[test]
fn rejects_invalid_journal_before_reuse() {
    let mut j = Journal::default();
    j.append(true).unwrap();
    let mut mismatch = j.clone();
    mismatch.accepted = 0;
    assert!(mismatch.validate().is_err());
    let mut corrupt = j.clone();
    corrupt.blocks[0][0] = corrupt.blocks[0][0].replace("local-operator", "unexpected");
    assert!(corrupt.validate().is_err());
    let mut extra = event(1, true, &json!("2026-01-01T00:00:00.000Z"));
    extra["metadata"]["extra"] = json!("unauthorized");
    j.blocks[0][0] = lasso_audit::plan_append("", extra).unwrap().line.unwrap();
    assert!(j.validate().is_err());
}

#[test]
fn optional_journals_preserve_the_previous_empty_encoding() {
    for has_login in [false, true] {
        for has_queue in [false, true] {
            let saved = Saved {
                login_audit: has_login.then(Journal::default),
                queue: has_queue.then(queue::Queue::default),
                ..Saved::default()
            };
            let encoded = serde_json::to_value(&saved).unwrap();
            assert_eq!(encoded.get("login_audit").is_some(), has_login);
            assert_eq!(encoded.get("queue").is_some(), has_queue);
            let decoded: Saved = serde_json::from_value(encoded).unwrap();
            assert_eq!(decoded.login_audit.is_some(), has_login);
            assert_eq!(decoded.queue.is_some(), has_queue);
        }
    }
}
