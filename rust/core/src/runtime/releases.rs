//! No URL, path, command or arguments in the journal.
use super::*;
use chrono::{DateTime, Utc};
use lasso_catalog::{Candidate, Selection};
use sha2::{Digest, Sha256};
pub(super) const RELEASES: &str = "service-releases-v1";
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReleaseAction {
    Check,
    Download,
    Install,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Release {
    manifest: String,
    checked: String,
    changed: String,
    active: Option<Candidate>,
    pending: Option<Candidate>,
    staged: bool,
    pinned: bool,
}
fn identity(m: &V) -> String {
    format!("{:x}", Sha256::digest(m.to_string()))
}
impl Runtime {
    pub(super) fn reconcile_releases(&mut self) -> Result<()> {
        let mut releases: BTreeMap<String, Release> = self
            .workspace
            .read(RELEASES)?
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default();
        ensure!(releases.len() <= 1000, "release limit");
        for (id, r) in &releases {
            DateTime::parse_from_rfc3339(&r.changed)?;
            DateTime::parse_from_rfc3339(&r.checked)?;
            let Some(m) = self
                .inventory
                .services
                .get(id)
                .filter(|m| identity(m) == r.manifest)
            else {
                if r.active.is_some() {
                    self.saved.installed.remove(id);
                    self.saved.selections.remove(id);
                }
                continue;
            };
            ensure!(!r.staged || r.pending.is_some(), "missing staged selection");
            for c in r.active.iter().chain(r.pending.iter()) {
                catalog(c.selection(&catalog(resolve(m, &Host::current()))?))?;
            }
            if let Some(active) = &r.active {
                ensure!(
                    self.saved.installed.get(id) == Some(&active.sha256),
                    "installed release mismatch"
                );
            }
        }
        releases.retain(|id, r| {
            self.inventory
                .services
                .get(id)
                .is_some_and(|m| identity(m) == r.manifest)
        });
        self.releases = releases;
        Ok(())
    }
    pub(super) fn active_selection(&self, id: &str) -> Result<Selection> {
        let base = catalog(resolve(&self.inventory.services[id], &Host::current()))?;
        if let Some(active) = self.releases.get(id).and_then(|r| r.active.as_ref()) {
            return catalog(active.selection(&base));
        }
        Ok(base)
    }
    pub fn release_status(&self, id: &str) -> Option<V> {
        let r = self.releases.get(id)?;
        let available = r
            .pending
            .as_ref()
            .map(|c| json!({"tag":c.tag,"version":null,"publishedAt":null}));
        let downloaded = r
            .pending
            .as_ref()
            .filter(|_| r.staged)
            .map(|c| json!({"tag":c.tag,"version":null,"downloadedAt":r.changed}));
        Some(
            json!({"state":if r.staged{"downloadedCandidate"}else if available.is_some(){"available"}else{"installed"},
            "updatedAt":r.changed,"lastCheck":{"checkedAt":r.checked,"status":if r.pinned{"pinned"}else if available.is_some(){"update_available"}else{"latest"}},
            "available":available,"downloadedCandidate":downloaded,"installDeferredAt":null,"failedAt":null}),
        )
    }
    pub fn release_plan(&self, id: &str, action: ReleaseAction) -> Result<()> {
        ensure!(!self.blocked, "unavailable");
        self.validate_current()?;
        let m = self.inventory.services.get(id).context("unknown service")?;
        if action == ReleaseAction::Check {
            return Ok(());
        }
        let r = self.releases.get(id).context("check required")?;
        ensure!(
            r.pending.is_some() && r.manifest == identity(m),
            "no verified candidate"
        );
        if action == ReleaseAction::Install {
            ensure!(
                r.staged
                    && !self.running(id)
                    && !self.retry.contains_key(id)
                    && !self.saved.desired.contains(id),
                "stopped service and verified staging required"
            );
            ensure!(
                m["updates"].get("installWindow").is_none() && m.get("hooks").is_none(),
                "unsupported installation policy"
            );
        }
        Ok(())
    }
    pub fn apply_release(
        &mut self,
        revision: u64,
        id: &str,
        action: ReleaseAction,
        offline: bool,
    ) -> Result<()> {
        self.broker_effect_allowed()?;
        ensure!(revision == self.revision, "stale release approval");
        self.release_plan(id, action)?;
        let m = &self.inventory.services[id];
        let cache = directory(&self.base, "artifacts")?;
        let installer = catalog(Installer::new(&cache))?;
        if action == ReleaseAction::Check {
            let policy = &m["updates"];
            ensure!(
                !offline
                    || policy.get("candidate").is_some()
                    || policy["enabled"] == false
                    || policy.get("track").is_none()
                    || policy["track"] == "pinned",
                "offline check unavailable"
            );
            let mut pending = catalog(installer.check_update(m))?;
            let pinned = pending.is_none();
            if let Some(c) = &pending {
                let current = self.active_selection(id)?;
                if current.tag == c.tag {
                    ensure!(
                        self.saved
                            .installed
                            .get(id)
                            .or(current.sha256.as_ref())
                            .is_none_or(|sha| sha.eq_ignore_ascii_case(&c.sha256)),
                        "release tag was replaced"
                    );
                    pending = None;
                }
            }
            self.validate_current()?;
            let old = self.releases.get(id);
            let staged = old.is_some_and(|r| r.staged && r.pending == pending);
            let now = Utc::now().to_rfc3339();
            self.releases.insert(
                id.into(),
                Release {
                    manifest: identity(m),
                    checked: now.clone(),
                    changed: if staged {
                        old.unwrap().changed.clone()
                    } else {
                        now
                    },
                    active: old.and_then(|r| r.active.clone()),
                    pending,
                    staged,
                    pinned,
                },
            );
        } else {
            let candidate = self.releases[id].pending.as_ref().unwrap().clone();
            let selection = catalog(candidate.selection(&catalog(resolve(m, &Host::current()))?))?;
            let receipt = catalog(installer.acquire(
                &selection,
                true,
                offline || action == ReleaseAction::Install,
            ))?;
            self.validate_current()?;
            let row = self.releases.get_mut(id).unwrap();
            row.changed = Utc::now().to_rfc3339();
            row.staged = action == ReleaseAction::Download;
            if action == ReleaseAction::Install {
                self.saved.selections.insert(id.into(), selection_id(m)?);
                self.saved.installed.insert(id.into(), receipt.sha256);
                row.active = row.pending.take();
            }
        }
        if action == ReleaseAction::Install {
            self.inbox_fact("release_installed", id, inbox::Fact::UpdateInstalled)?;
        }
        self.persist("release_recorded", Some(id))
    }
}
