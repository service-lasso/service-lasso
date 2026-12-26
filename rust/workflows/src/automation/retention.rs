//! Only the engine can submit a schedule:* key. Preserve each actual
//! submission and the latest generated slot, even when space is scarce.
use super::*;
use std::collections::{BTreeMap, HashSet};
const WINDOW: usize = 8;
const BATCH: usize = 32;
fn invalid() -> crate::PlanError {
    error("workflow_storage", "invalid recurrence boundary")
}

fn successor(root: &Run, r: &Run, previous: u64) -> Result<bool> {
    Ok(r.key == format!("schedule:{}:{}", root.id, r.due_at_ms)
        && r.fingerprint == root.fingerprint
        && r.service == root.service
        && r.parameters == root.parameters
        && r.policy == root.policy
        && r.action_id == root.action_id
        && r.schedule == root.schedule
        && root.schedule.next_after(previous)? == Some(r.due_at_ms))
}

impl Ledger {
    pub(super) fn next_id(&self, offset: usize) -> Result<String> {
        // A newest family member is never retired. A newly assigned maximum
        // therefore survives even when this generation was interrupted.
        let max = self
            .runs
            .iter()
            .filter_map(|r| r.id.strip_prefix("run-")?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        Ok(format!(
            "run-{}",
            max.checked_add(offset as u64 + 1).ok_or_else(invalid)?
        ))
    }
    pub(super) fn boundaries(&self) -> Result<()> {
        let families = self.runs.iter().filter(|r| {
            r.cooperative.is_some() && r.id == r.origin && self.retired.contains_key(&r.id)
        });
        if !families
            .map(|r| &r.id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .eq(self.commitments.keys())
            || self
                .commitments
                .values()
                .any(|h| h.len() != 64 || !h.bytes().all(|b| b.is_ascii_hexdigit()))
            || (self.version < 4 && (self.version == 3) == self.retired.is_empty())
        {
            return Err(invalid());
        }
        if self.version < 3 {
            return Ok(());
        }
        let mut families = BTreeMap::new();
        let mut matched = 0;
        for r in &self.runs {
            if r.id == r.origin {
                let first = if let Some(through) = self.retired.get(&r.origin) {
                    if *through <= r.due_at_ms {
                        return Err(invalid());
                    }
                    r.schedule.validate_due(*through)?;
                    *through
                } else {
                    r.due_at_ms
                };
                if families.insert(&r.origin, (r, first, false)).is_some() {
                    return Err(invalid());
                }
                continue;
            }
            let (root, previous, seen) = families.get_mut(&r.origin).ok_or_else(invalid)?;
            if !successor(root, r, *previous)? {
                return Err(invalid());
            }
            if !*seen && self.retired.contains_key(&r.origin) {
                matched += 1
            }
            *previous = r.due_at_ms;
            *seen = true;
        }
        if matched != self.retired.len() {
            return Err(invalid());
        }
        Ok(())
    }
}
impl Engine {
    pub(super) fn retire_occurrences(
        &mut self,
        owned: bool,
        mut commit: impl FnMut(&str, Option<&str>, &str, &[&Run]) -> Result<()>,
    ) -> Result<()> {
        let mut families = BTreeMap::<&str, Vec<&Run>>::new();
        for r in &self.ledger.runs {
            if r.id != r.origin && r.cooperative.is_some() == owned {
                families.entry(&r.origin).or_default().push(r)
            }
        }
        if !families.values().any(|v| v.len() > 1) {
            return Ok(());
        }
        let pressure = self.ledger.runs.len() >= LIMIT - 8 || self.saved_bytes >= MAX_BYTES / 2;
        let keep = if pressure || owned { 1 } else { WINDOW };
        let mut remove = HashSet::new();
        let mut retired = self.ledger.retired.clone();
        let mut commitments = self.ledger.commitments.clone();
        for (origin, rows) in families {
            if rows.len() <= keep || (!owned && !pressure && rows.len() <= BATCH) {
                continue;
            }
            let root = self
                .ledger
                .runs
                .iter()
                .find(|r| r.id == origin && r.origin == origin)
                .ok_or_else(invalid)?;
            let mut due = retired.get(origin).copied().unwrap_or(root.due_at_ms);
            let mut batch = vec![];
            for r in &rows[..rows.len() - keep] {
                if (owned && !completed(r))
                    || !matches!(r.status, Status::Succeeded | Status::Skipped)
                    || r.tasks.iter().any(|t| {
                        !matches!(t.status, Status::Succeeded | Status::Skipped)
                            || t.retry_at_ms.is_some()
                    })
                    || r.schedule_error.is_some()
                    || self.ledger.last_run.as_ref() == Some(&r.id)
                {
                    break;
                }
                if !successor(root, r, due)? {
                    return Err(invalid());
                }
                due = r.due_at_ms;
                remove.insert(r.id.clone());
                batch.push(*r);
                retired.insert(origin.to_owned(), due);
            }
            if owned && !batch.is_empty() {
                let family = family_key(root)?;
                let old = commitments.get(origin).map(String::as_str);
                let mut hash = old.unwrap_or(&family).to_owned();
                for row in &batch {
                    hash = advance(&hash, row)?;
                }
                commit(&family, old, &hash, &batch)?;
                commitments.insert(origin.to_owned(), hash);
            }
        }
        if remove.is_empty() {
            return Ok(());
        }
        let mut candidate = self.ledger.clone();
        candidate.runs.retain(|r| !remove.contains(&r.id));
        candidate.retired = retired;
        candidate.version = candidate.version.max(3);
        candidate.commitments = commitments;
        candidate.boundaries()?;
        self.ledger = candidate;
        self.save()
    }
}

fn completed(r: &Run) -> bool {
    matches!(r.status, Status::Succeeded | Status::Skipped)
        && r.schedule_error.is_none()
        && r.tasks.iter().all(|t| {
            t.retry_at_ms.is_none()
                && matches!(
                    (t.status.clone(), t.attempts),
                    (Status::Succeeded, 1) | (Status::Skipped, 0)
                )
        })
}
fn hash(value: impl Serialize) -> Result<String> {
    use sha2::{Digest, Sha256};
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&value).map_err(|_| invalid())?)
    ))
}
fn family_key(root: &Run) -> Result<String> {
    hash(("owned-family-v4", &root.id, &root.key, &root.fingerprint))
}
fn advance(previous: &str, r: &Run) -> Result<String> {
    hash((previous, &r.id, &r.key, r.due_at_ms, &r.status, &r.tasks))
}
impl Engine {
    pub fn retire_owned(
        &mut self,
        commit: impl FnMut(&str, Option<&str>, &str, &[&Run]) -> Result<()>,
    ) -> Result<()> {
        if self.poisoned {
            return Err(invalid());
        }
        self.retire_occurrences(true, commit)
    }
    /// Present floor first, followed by verifiable completed prefixes in
    /// case the command commit preceded an interrupted workflow replacement.
    pub fn coverage_floors(&self) -> Result<BTreeMap<String, Vec<String>>> {
        let mut floors = BTreeMap::new();
        for root in self
            .ledger
            .runs
            .iter()
            .filter(|r| r.id == r.origin && r.cooperative.is_some())
        {
            let family = family_key(root)?;
            let mut head = self
                .ledger
                .commitments
                .get(&root.id)
                .unwrap_or(&family)
                .clone();
            let mut proof = vec![head.clone()];
            let mut slots = self
                .ledger
                .runs
                .iter()
                .filter(|r| r.origin == root.id && r.id != r.origin)
                .peekable();
            while let Some(row) = slots.next() {
                if !completed(row) || slots.peek().is_none() {
                    break;
                }
                head = advance(&head, row)?;
                proof.push(head.clone());
            }
            floors.insert(family, proof);
        }
        Ok(floors)
    }
}
