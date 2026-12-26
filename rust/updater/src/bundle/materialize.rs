//! Held byte preparation only. No runtime selection, launch or retirement grant.
use super::{
    authority::Lease,
    files::{Files, Identity},
    *,
};
use cap_std::fs::File;
use lasso_state::{ArtifactGuard, ArtifactProfile, Change};
use ring::rand::{SecureRandom, SystemRandom};
use std::{path::Path, rc::Rc};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterializePhase {
    Intent,
    Directory,
    FileIdentity,
    Copied,
    Complete,
}
pub(super) const KEY: &str = "core-bundle-materializations-v1";
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    envelope: Envelope,
    profile: Option<ArtifactProfile>,
    files: BTreeMap<String, Identity>,
    complete: bool,
}
/// Keeps prepared bytes and the original installation lease alive. Drop retains
/// all durable files; it cannot prove runtime stop or grant automatic cleanup.
pub struct Materialization {
    pub(super) envelope: Envelope,
    pub(super) profile: ArtifactProfile,
    pub(super) files: Files,
    pub(super) identities: BTreeMap<String, Identity>,
    pub(super) held: Vec<File>,
    pub(super) release: Release,
    // Drop extracted handles before releasing lifetime and installation leases.
    pub(super) guard: Option<ArtifactGuard>,
    pub(super) _installation: Rc<Lease>,
}
impl Materialization {
    pub fn check(&mut self) -> Result<()> {
        self.guard
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("materialization retirement begun"))?
            .check()?;
        self.check_payload()?;
        self.guard.as_mut().unwrap().check()?;
        Ok(())
    }
    pub(super) fn check_payload(&self) -> Result<()> {
        self._installation.files.check()?;
        self._installation.workspace.borrow().generation()?;
        ensure!(
            self.profile.release_fingerprint() == crate::digest(self.envelope.payload.as_bytes()),
            "materialization release binding changed"
        );
        let mut expected = self.release.files.keys().cloned().collect::<Vec<_>>();
        expected.push(".bundle-lifetime.json".into());
        expected.sort();
        ensure!(
            self.files.inventory()? == expected,
            "materialization inventory changed"
        );
        for (index, (name, id)) in self.identities.iter().enumerate() {
            let expected = &self.release.files[name];
            let file = self.files.read_runtime(name, id, expected)?;
            Files::runtime_mode(&self.held[index], expected.executable)?;
            ensure!(
                self.files.held_identity(&self.held[index], id)?
                    && file.metadata()?.len() == self.held[index].metadata()?.len(),
                "held materialization changed"
            );
        }
        Ok(())
    }
    /// Verified preparation location, deliberately not an execution permit.
    pub fn directory(&self) -> &Path {
        self.profile.directory()
    }
    pub fn profile(&self) -> &ArtifactProfile {
        &self.profile
    }
}
impl Store {
    pub(super) fn without_prepared_profile(
        &self,
        profile: &ArtifactProfile,
    ) -> Result<serde_json::Value> {
        let mut records: BTreeMap<String, Record> = self
            .document(KEY)?
            .map(serde_json::from_value)
            .transpose()?
            .ok_or_else(|| anyhow::anyhow!("prepared custody missing"))?;
        let encoded = profile.encoded()?;
        let matched = records
            .iter()
            .filter(|(_, record)| {
                record
                    .profile
                    .as_ref()
                    .is_some_and(|p| p.encoded().is_ok_and(|s| s == encoded))
            })
            .map(|(nonce, _)| nonce.clone())
            .collect::<Vec<_>>();
        ensure!(matched.len() == 1, "prepared custody ambiguous");
        records.remove(&matched[0]);
        Ok(serde_json::to_value(records)?)
    }
    pub(super) fn check_prepared_profile(
        &self,
        envelope: &Envelope,
        profile: &ArtifactProfile,
    ) -> Result<()> {
        let records: BTreeMap<String, Record> = self
            .document(KEY)?
            .map(serde_json::from_value)
            .transpose()?
            .ok_or_else(|| anyhow::anyhow!("prepared custody missing"))?;
        ensure!(records.len() <= 8, "prepared custody capacity");
        let encoded = profile.encoded()?;
        let (nonce, record) = records
            .iter()
            .find(|(_, record)| {
                record
                    .profile
                    .as_ref()
                    .is_some_and(|p| p.encoded().is_ok_and(|value| value == encoded))
            })
            .ok_or_else(|| anyhow::anyhow!("prepared custody unknown"))?;
        let release = verify(&self.trust, envelope, false)?;
        ensure!(
            record.complete
                && record.envelope.payload == envelope.payload
                && crate::hex(nonce, 64)
                && profile.directory() == self.lease.files.runtime_path(nonce)
                && profile.release_fingerprint() == crate::digest(envelope.payload.as_bytes())
                && record.files.keys().eq(release.release().files.keys()),
            "prepared custody changed"
        );
        let mut guard = ArtifactGuard::acquire(profile.clone())?;
        let files = Files::open(profile.directory())?;
        let mut expected = release.release().files.keys().cloned().collect::<Vec<_>>();
        expected.push(".bundle-lifetime.json".into());
        expected.sort();
        ensure!(files.inventory()? == expected, "prepared inventory changed");
        for (name, id) in &record.files {
            files.read_runtime(name, id, &release.release().files[name])?;
        }
        guard.check()?;
        Ok(())
    }
    pub(super) fn reopen_prepared_profile(
        &self,
        profile: &ArtifactProfile,
    ) -> Result<Materialization> {
        let records: BTreeMap<String, Record> = self
            .document(KEY)?
            .map(serde_json::from_value)
            .transpose()?
            .ok_or_else(|| anyhow::anyhow!("prepared custody missing"))?;
        ensure!(records.len() <= 8, "prepared custody capacity");
        let encoded = profile.encoded()?;
        let matching = records
            .iter()
            .filter(|(_, record)| {
                record
                    .profile
                    .as_ref()
                    .is_some_and(|p| p.encoded().is_ok_and(|value| value == encoded))
            })
            .collect::<Vec<_>>();
        ensure!(matching.len() == 1, "prepared custody unknown or ambiguous");
        let (nonce, record) = matching[0];
        let verified = verify(&self.trust, &record.envelope, false)?;
        let (original, contents) = self.retained_archive(&verified.release().sha256)?;
        ensure!(
            record.complete
                && crate::hex(nonce, 64)
                && profile.directory() == self.lease.files.runtime_path(nonce)
                && profile.release_fingerprint()
                    == crate::digest(record.envelope.payload.as_bytes())
                && record.files.keys().eq(verified.release().files.keys())
                && original.envelope().payload == record.envelope.payload
                && contents.runtime_qualified(),
            "prepared runtime custody changed"
        );
        let guard = ArtifactGuard::acquire(profile.clone())?;
        let files = Files::open(profile.directory())?;
        let held = record
            .files
            .iter()
            .map(|(name, id)| files.read_runtime(name, id, &verified.release().files[name]))
            .collect::<Result<Vec<_>>>()?;
        let mut prepared = Materialization {
            envelope: record.envelope.clone(),
            profile: profile.clone(),
            files,
            identities: record.files.clone(),
            held,
            release: verified.release().clone(),
            guard: Some(guard),
            _installation: Rc::clone(&self.lease),
        };
        prepared.check()?;
        Ok(prepared)
    }
    /// Prepare a fresh private copy from current enrolled-key retained bytes.
    /// Existing incomplete preparations are preserved and never replayed/deleted.
    pub fn materialize_retained(&mut self, sha: &str) -> Result<Materialization> {
        self.materialize_retained_observed(sha, |_| {})
    }
    pub fn materialize_retained_observed(
        &mut self,
        sha: &str,
        mut observed: impl FnMut(MaterializePhase),
    ) -> Result<Materialization> {
        let (verified, contents) = self.retained_archive(sha)?;
        ensure!(
            contents.runtime_qualified(),
            "bundle lacks required lifetime protocol"
        );
        let mut records: BTreeMap<String, Record> = self
            .document(KEY)?
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default();
        ensure!(records.len() < 8, "materialization capacity");
        for (nonce, record) in &records {
            let prior = verify(&self.trust, &record.envelope, false)?;
            let profile = record
                .profile
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("incomplete materialization retained"))?;
            ensure!(
                crate::hex(nonce, 64)
                    && record.complete
                    && prior.release().sequence <= self.highest_sequence()?
                    && profile.directory() == self.lease.files.runtime_path(nonce)
                    && record.files.keys().eq(prior.release().files.keys())
                    && profile.release_fingerprint()
                        == crate::digest(record.envelope.payload.as_bytes()),
                "invalid or incomplete materialization retained"
            );
            let mut prior_guard = ArtifactGuard::acquire(profile.clone())?;
            let files = Files::open(profile.directory())?;
            let mut names = prior.release().files.keys().cloned().collect::<Vec<_>>();
            names.push(".bundle-lifetime.json".into());
            names.sort();
            ensure!(
                files.inventory()? == names,
                "prior materialization inventory changed"
            );
            for (name, id) in &record.files {
                let expected = &prior.release().files[name];
                files.read_runtime(name, id, expected)?;
            }
            prior_guard.check()?;
        }
        let mut entropy = [0; 32];
        SystemRandom::new()
            .fill(&mut entropy)
            .map_err(|_| anyhow::anyhow!("materialization entropy unavailable"))?;
        let nonce = entropy
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect::<String>();
        let envelope = verified.envelope().clone();
        records.insert(
            nonce.clone(),
            Record {
                envelope: envelope.clone(),
                profile: None,
                files: BTreeMap::new(),
                complete: false,
            },
        );
        self.persist_documents(vec![Change::put(KEY, serde_json::to_value(&records)?)])?;
        observed(MaterializePhase::Intent);
        let profile = self
            .lease
            .files
            .profile(&nonce, &crate::digest(envelope.payload.as_bytes()))?;
        let guard = ArtifactGuard::acquire(profile.clone())?;
        records.get_mut(&nonce).unwrap().profile = Some(profile.clone());
        self.persist_documents(vec![Change::put(KEY, serde_json::to_value(&records)?)])?;
        observed(MaterializePhase::Directory);
        let files = Files::open(profile.directory())?;
        let mut held = Vec::new();
        for (name, bytes) in contents.files() {
            let (mut file, id) = files.create(name)?;
            records
                .get_mut(&nonce)
                .unwrap()
                .files
                .insert(name.clone(), id.clone());
            self.persist_documents(vec![Change::put(KEY, serde_json::to_value(&records)?)])?;
            observed(MaterializePhase::FileIdentity);
            files.write(&mut file, name, &id, bytes)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = if verified.release().files[name].executable {
                    0o500
                } else {
                    0o400
                };
                file.set_permissions(cap_std::fs::Permissions::from_std(
                    std::fs::Permissions::from_mode(mode),
                ))?;
            }
            drop(file);
            let expected = &verified.release().files[name];
            held.push(files.read_runtime(name, &id, expected)?);
            observed(MaterializePhase::Copied);
        }
        records.get_mut(&nonce).unwrap().complete = true;
        let mut materialized = Materialization {
            _installation: Rc::clone(&self.lease),
            envelope,
            profile,
            guard: Some(guard),
            files,
            identities: records[&nonce].files.clone(),
            held,
            release: verified.release().clone(),
        };
        materialized.check()?;
        self.persist_documents(vec![Change::put(KEY, serde_json::to_value(records)?)])?;
        observed(MaterializePhase::Complete);
        Ok(materialized)
    }
}
