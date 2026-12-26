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
pub(super) const SNAPSHOTS: &str = "service-release-snapshots-v1";
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    candidate: Candidate,
    baseline: bool,
    content: String,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Snapshot {
    manifest: String,
    current: Endpoint,
    previous: Endpoint,
}
fn receipt_commitment(receipt: &lasso_catalog::Receipt) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(
            &receipt.sha256,
            receipt.size,
            &receipt.files
        ))?)
    ))
}
pub(super) fn load_snapshots(ws: &Workspace) -> Result<BTreeMap<String, Snapshot>> {
    decode_snapshots(ws.read(SNAPSHOTS)?)
}
fn decode_snapshots(document: Option<V>) -> Result<BTreeMap<String, Snapshot>> {
    let rows: BTreeMap<String, Snapshot> = document
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();
    ensure!(rows.len() <= 256, "update snapshot capacity");
    for (id, row) in &rows {
        part(id)?;
        ensure!(
            row.manifest.len() == 64 && row.manifest.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid update snapshot"
        );
        for endpoint in [&row.current, &row.previous] {
            let c = &endpoint.candidate;
            ensure!(
                endpoint.content.len() == 64
                    && endpoint.content.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid receipt commitment"
            );
            ensure!(
                !c.tag.is_empty()
                    && c.tag.len() <= 128
                    && !c.tag.chars().any(char::is_control)
                    && c.sha256.len() == 64
                    && c.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid update snapshot"
            );
        }
    }
    Ok(rows)
}
impl Runtime {
    pub(super) fn managed_current_identity(&self, id: &str) -> Result<String> {
        Ok(format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&self.verified_current(id)?)?)
        ))
    }
    pub(super) fn managed_release_content(
        &self,
        id: &str,
        force: bool,
    ) -> Result<(String, String)> {
        self.validate_current()?;
        let manifest = self.inventory.services.get(id).context("unknown service")?;
        update_policy::install_allowed(manifest, force, Utc::now())?;
        let row = self.releases.get(id).context("staged release required")?;
        ensure!(
            row.staged && row.manifest == identity(manifest),
            "staged release required"
        );
        let candidate = row.pending.as_ref().context("candidate required")?;
        let selection =
            catalog(candidate.selection(&catalog(resolve(manifest, &Host::current()))?))?;
        let receipt = catalog(Installer::verify_cached(
            &self.base.join("artifacts"),
            &selection,
        ))?;
        if self.release_snapshots.contains_key(id) {
            self.verified_snapshot(id)?;
        } else {
            ensure!(self.release_snapshots.len() < 256, "snapshot capacity");
        }
        Ok((
            self.managed_current_identity(id)?,
            format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&(
                    candidate,
                    receipt_commitment(&receipt)?
                ))?)
            ),
        ))
    }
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
    /// Read the installed selection, never the available or staged candidate.
    pub fn installed_release_tag(&self, id: &str) -> Option<String> {
        let installed = self.saved.installed.get(id)?;
        let active = self.active_selection(id).ok()?;
        if active
            .sha256
            .as_ref()
            .is_some_and(|sha| !sha.eq_ignore_ascii_case(installed))
        {
            return None;
        }
        Some(active.tag)
    }
    /// Revalidate the exact staged payload without attempting acquisition.
    pub fn staged_release_valid(&self, id: &str) -> Result<()> {
        self.release_plan(id, ReleaseAction::Install)?;
        let candidate = self.releases[id]
            .pending
            .as_ref()
            .context("verified candidate required")?;
        let manifest = &self.inventory.services[id];
        let selection =
            catalog(candidate.selection(&catalog(resolve(manifest, &Host::current()))?))?;
        let receipt = catalog(Installer::verify_cached(
            &self.base.join("artifacts"),
            &selection,
        ))?;
        ensure!(
            receipt.sha256.eq_ignore_ascii_case(&candidate.sha256),
            "candidate digest changed"
        );
        Ok(())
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
    fn endpoint_selection(&self, id: &str, endpoint: &Endpoint) -> Result<Selection> {
        let base = catalog(resolve(
            self.inventory.services.get(id).context("unknown service")?,
            &Host::current(),
        ))?;
        if endpoint.baseline {
            ensure!(
                base.tag == endpoint.candidate.tag
                    && base
                        .sha256
                        .as_ref()
                        .is_none_or(|sha| sha.eq_ignore_ascii_case(&endpoint.candidate.sha256)),
                "baseline snapshot changed"
            );
            Ok(base)
        } else {
            catalog(endpoint.candidate.selection(&base))
        }
    }
    fn verify_endpoint(&self, id: &str, endpoint: &Endpoint) -> Result<()> {
        let selection = self.endpoint_selection(id, endpoint)?;
        let receipt = catalog(Installer::verify_cached(
            &self.base.join("artifacts"),
            &selection,
        ))?;
        ensure!(
            receipt
                .sha256
                .eq_ignore_ascii_case(&endpoint.candidate.sha256)
                && receipt_commitment(&receipt)? == endpoint.content,
            "snapshot digest differs"
        );
        Ok(())
    }
    fn verified_current(&self, id: &str) -> Result<Endpoint> {
        let selection = self.active_selection(id)?;
        let installed = self
            .saved
            .installed
            .get(id)
            .context("previous installation required")?;
        ensure!(
            selection
                .sha256
                .as_ref()
                .is_none_or(|sha| sha.eq_ignore_ascii_case(installed)),
            "current selection differs"
        );
        let receipt = catalog(Installer::verify_cached(
            &self.base.join("artifacts"),
            &selection,
        ))?;
        ensure!(
            receipt.sha256.eq_ignore_ascii_case(installed),
            "installed digest differs"
        );
        Ok(Endpoint {
            candidate: Candidate {
                tag: selection.tag,
                sha256: receipt.sha256.clone(),
            },
            baseline: self.releases.get(id).is_none_or(|r| r.active.is_none()),
            content: receipt_commitment(&receipt)?,
        })
    }
    fn verified_snapshot(&self, id: &str) -> Result<&Snapshot> {
        let row = self
            .release_snapshots
            .get(id)
            .context("previous snapshot required")?;
        ensure!(
            row.manifest == identity(self.inventory.services.get(id).context("unknown service")?)
                && row.current == self.verified_current(id)?,
            "snapshot current selection changed"
        );
        self.verify_endpoint(id, &row.previous)?;
        Ok(row)
    }
    pub fn release_rollback_readiness(&self, id: &str) -> V {
        let current = !self.blocked
            && self.validate_current().is_ok()
            && self.inventory.services.contains_key(id)
            && self.verified_current(id).is_ok();
        let prior = current && self.verified_snapshot(id).is_ok();
        let stale = self.release_snapshots.contains_key(id) && !prior;
        let check = |id: &str, ready: bool, blocked: bool| {
            json!({"id":id,"status":if ready{"ready"}else if blocked{"blocked"}else{"warning"},
            "reason":if ready{"Verified native evidence is available."}else{"Verified native evidence is unavailable."},"evidence":{"available":ready}})
        };
        let checks = vec![
            check("previous_install_state", current, true),
            check("current_artifact_reference", current, true),
            check("rollback_hook_support", false, false),
            check("running_service_policy", !self.running(id), false),
            check("backup_availability", prior, stale),
        ];
        let blocked = checks
            .iter()
            .filter(|v| v["status"] == "blocked")
            .map(|v| v["id"].clone())
            .collect::<Vec<_>>();
        let warnings = checks
            .iter()
            .filter(|v| v["status"] == "warning")
            .map(|v| v["id"].clone())
            .collect::<Vec<_>>();
        json!({"status":if !blocked.is_empty(){"blocked"}else if !warnings.is_empty(){"warning"}else{"ready"},"checks":checks,"blocked":blocked,"warnings":warnings})
    }
    /// Trusted orchestration only: no remote rollback route or filesystem input.
    pub fn restore_release(&mut self, revision: u64, id: &str) -> Result<()> {
        self.broker_effect_allowed()?;
        ensure!(
            !self.blocked && revision == self.revision,
            "stale release restoration"
        );
        self.validate_current()?;
        ensure!(
            self.inbox.admits(1)
                && !self.running(id)
                && !self.retry.contains_key(id)
                && !self.saved.desired.contains(id),
            "stopped owner and notification capacity required"
        );
        let snapshot = self.verified_snapshot(id)?.clone();
        ensure!(
            self.inventory.services[id].get("hooks").is_none(),
            "unsupported restoration hooks"
        );
        let release = self
            .releases
            .get_mut(id)
            .context("release state required")?;
        release.active =
            (!snapshot.previous.baseline).then_some(snapshot.previous.candidate.clone());
        release.pending =
            (!snapshot.current.baseline).then_some(snapshot.current.candidate.clone());
        release.staged = release.pending.is_some();
        release.changed = Utc::now().to_rfc3339();
        release.pinned = false;
        self.saved
            .installed
            .insert(id.into(), snapshot.previous.candidate.sha256.clone());
        self.saved
            .selections
            .insert(id.into(), selection_id(&self.inventory.services[id])?);
        self.release_snapshots.insert(
            id.into(),
            Snapshot {
                manifest: snapshot.manifest,
                current: snapshot.previous,
                previous: snapshot.current,
            },
        );
        self.inbox_fact("release_restored", id, inbox::Fact::UpdateInstalled)?;
        self.persist("release_restored", Some(id))
    }
    pub fn release_plan(&self, id: &str, action: ReleaseAction) -> Result<()> {
        self.release_plan_with_force(id, action, false)
    }
    pub fn release_plan_with_force(
        &self,
        id: &str,
        action: ReleaseAction,
        force: bool,
    ) -> Result<()> {
        ensure!(!self.blocked, "unavailable");
        self.validate_current()?;
        let m = self.inventory.services.get(id).context("unknown service")?;
        ensure!(
            self.inbox.admits(1) && (!force || action == ReleaseAction::Install),
            "update notification capacity or force scope unavailable"
        );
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
            update_policy::install_allowed(m, force, Utc::now())?;
            self.verified_current(id)?;
            if self.release_snapshots.contains_key(id) {
                self.verified_snapshot(id)?;
            } else {
                ensure!(
                    self.release_snapshots.len() < 256,
                    "update snapshot capacity"
                );
            }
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
        self.apply_release_with_force(revision, id, action, offline, false)
    }
    pub fn apply_release_with_force(
        &mut self,
        revision: u64,
        id: &str,
        action: ReleaseAction,
        offline: bool,
        force: bool,
    ) -> Result<()> {
        self.broker_effect_allowed()?;
        ensure!(
            !self.blocked && revision == self.revision,
            "stale release approval"
        );
        self.validate_current()?;
        ensure!(
            self.inventory.services.contains_key(id) && self.inbox.admits(1),
            "update source or notification capacity unavailable"
        );
        let outcome = self.apply_release_inner(revision, id, action, offline, force);
        if outcome.is_err() && !self.blocked {
            self.inbox_fact("release_failed", id, inbox::Fact::UpdateFailed)?;
            self.persist("release_failed", Some(id))?;
        }
        outcome
    }
    fn apply_release_inner(
        &mut self,
        revision: u64,
        id: &str,
        action: ReleaseAction,
        offline: bool,
        force: bool,
    ) -> Result<()> {
        ensure!(revision == self.revision, "stale release approval");
        self.release_plan_with_force(id, action, force)?;
        let previous = (action == ReleaseAction::Install)
            .then(|| self.verified_current(id))
            .transpose()?;
        let old_pending = self.releases.get(id).and_then(|r| r.pending.clone());
        let old_staged = self.releases.get(id).is_some_and(|r| r.staged);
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
            let content = receipt_commitment(&receipt)?;
            let row = self.releases.get_mut(id).unwrap();
            row.changed = Utc::now().to_rfc3339();
            row.staged = action == ReleaseAction::Download;
            if action == ReleaseAction::Install {
                self.saved.selections.insert(id.into(), selection_id(m)?);
                self.saved.installed.insert(id.into(), receipt.sha256);
                row.active = row.pending.take();
                self.release_snapshots.insert(
                    id.into(),
                    Snapshot {
                        manifest: identity(m),
                        current: Endpoint {
                            candidate: candidate.clone(),
                            baseline: false,
                            content,
                        },
                        previous: previous.unwrap(),
                    },
                );
            }
        }
        if action == ReleaseAction::Install {
            self.inbox_fact("release_installed", id, inbox::Fact::UpdateInstalled)?;
        } else if action == ReleaseAction::Download && !old_staged {
            self.inbox_fact("release_downloaded", id, inbox::Fact::UpdateDownloaded)?;
        } else if action == ReleaseAction::Check
            && self.releases[id].pending.is_some()
            && self.releases[id].pending != old_pending
        {
            self.inbox_fact("release_available", id, inbox::Fact::UpdateAvailable)?;
        }
        self.persist("release_recorded", Some(id))
    }
}

/// Structural evidence only. Does not resolve a catalog, acquire assets or approve rollback.
pub fn inspect_settled_updates(snapshot: &lasso_state::Snapshot) -> Result<()> {
    let docs = &snapshot.documents;
    managed_update::inspect(docs.get(managed_update::KEY).cloned())?;
    let saved: Saved = docs
        .get(super::KEY)
        .cloned()
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();
    let rows: BTreeMap<String, Release> = docs
        .get(RELEASES)
        .cloned()
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();
    let snapshots = decode_snapshots(docs.get(SNAPSHOTS).cloned())?;
    ensure!(rows.len() <= 1000, "release limit");
    for (id, row) in &rows {
        part(id)?;
        ensure!(
            row.manifest.len() == 64 && row.manifest.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid manifest binding"
        );
        DateTime::parse_from_rfc3339(&row.checked)?;
        DateTime::parse_from_rfc3339(&row.changed)?;
        ensure!(
            !row.staged || row.pending.is_some(),
            "missing staged release"
        );
        for c in row.active.iter().chain(row.pending.iter()) {
            catalog(c.validate_record())?;
        }
        if let Some(active) = &row.active {
            ensure!(
                saved.installed.get(id) == Some(&active.sha256) && snapshots.contains_key(id),
                "missing active binding"
            );
        }
    }
    for (id, pair) in &snapshots {
        let release = rows.get(id).context("orphan release snapshot")?;
        for endpoint in [&pair.current, &pair.previous] {
            if endpoint.baseline {
                // The snapshot decoder checked length, controls and pin. Catalog
                // baselines allow literal slash tags and "pinned", unlike updates.
                ensure!(
                    !matches!(endpoint.candidate.tag.as_str(), "latest" | "stable"),
                    "moving baseline"
                );
            } else {
                catalog(endpoint.candidate.validate_record())?;
            }
        }
        ensure!(
            pair.manifest == release.manifest
                && pair.current.candidate != pair.previous.candidate
                && !(pair.current.baseline && pair.previous.baseline)
                && saved.installed.get(id) == Some(&pair.current.candidate.sha256)
                && release.active.as_ref()
                    == (!pair.current.baseline).then_some(&pair.current.candidate),
            "inconsistent release snapshot"
        );
    }
    Ok(())
}
