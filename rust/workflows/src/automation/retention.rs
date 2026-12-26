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
        if (self.version == 3) == self.retired.is_empty() {
            return Err(invalid());
        }
        if self.version != 3 {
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
    pub(super) fn retire_occurrences(&mut self) -> Result<()> {
        let mut families = BTreeMap::<&str, Vec<&Run>>::new();
        for r in &self.ledger.runs {
            if r.id != r.origin {
                families.entry(&r.origin).or_default().push(r)
            }
        }
        if !families.values().any(|v| v.len() > 1) {
            return Ok(());
        }
        let pressure = self.ledger.runs.len() >= LIMIT - 8 || self.saved_bytes >= MAX_BYTES / 2;
        let keep = if pressure { 1 } else { WINDOW };
        let mut remove = HashSet::new();
        let mut retired = self.ledger.retired.clone();
        for (origin, rows) in families {
            if rows.len() <= keep || (!pressure && rows.len() <= BATCH) {
                continue;
            }
            let root = self
                .ledger
                .runs
                .iter()
                .find(|r| r.id == origin && r.origin == origin)
                .ok_or_else(invalid)?;
            let mut due = retired.get(origin).copied().unwrap_or(root.due_at_ms);
            for r in &rows[..rows.len() - keep] {
                if !matches!(r.status, Status::Succeeded | Status::Skipped)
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
                retired.insert(origin.to_owned(), due);
            }
        }
        if remove.is_empty() {
            return Ok(());
        }
        let mut candidate = self.ledger.clone();
        candidate.runs.retain(|r| !remove.contains(&r.id));
        candidate.retired = retired;
        candidate.version = 3;
        candidate.boundaries()?;
        self.ledger = candidate;
        self.save()
    }
}
