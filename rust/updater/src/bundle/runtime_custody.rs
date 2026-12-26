//! Durable accounting only. These records cannot create runtime authority.
use super::*;
use lasso_native::native_socket::Captured;
use lasso_state::{ArtifactProfile, NativeInstance};
use std::rc::Rc;
pub(super) const KEY: &str = "core-bundle-runtime-custody-v1";
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Intent {
    profile: ArtifactProfile,
    release_fingerprint: String,
    binding: Option<NativeInstance>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    retiring: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Ledger {
    schema_version: u8,
    rows: BTreeMap<String, Intent>,
}
impl Store {
    fn runtime_ledger(&self) -> Result<Ledger> {
        let value = self.document(KEY)?;
        let ledger = value
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or(Ledger {
                schema_version: 1,
                rows: BTreeMap::new(),
            });
        ensure!(
            ledger.schema_version == 1 && ledger.rows.len() <= 8,
            "invalid runtime custody ledger"
        );
        for (tag, row) in &ledger.rows {
            ensure!(
                crate::hex(tag, 64)
                    && row.profile.tag()? == *tag
                    && row.profile.release_fingerprint() == row.release_fingerprint,
                "runtime custody profile mismatch"
            );
            if let Some(binding) = &row.binding {
                binding.validate()?;
                ensure!(
                    binding.artifact_tag.as_deref() == Some(tag.as_str()),
                    "runtime custody binding mismatch"
                );
            }
        }
        Ok(ledger)
    }
    fn runtime_prepared(&self, prepared: &mut Materialization) -> Result<()> {
        ensure!(
            Rc::ptr_eq(&self.lease, &prepared._installation),
            "foreign materialization owner"
        );
        prepared.check()?;
        self.check_prepared_profile(&prepared.envelope, &prepared.profile)?;
        let verified = verify(&self.trust, &prepared.envelope, false)?;
        let (retained, contents) = self.retained_archive(&verified.release().sha256)?;
        ensure!(
            retained.envelope().payload == prepared.envelope.payload
                && contents.runtime_qualified(),
            "runtime retained release changed"
        );
        Ok(())
    }
    /// Reopen only a complete recorded live owner. The verified channel performs
    /// a fresh same-socket capture here; a caller's saved receipt cannot suffice.
    /// This operation changes no durable state and grants no launch/selection.
    pub fn reopen_runtime(
        &self,
        channel: &mut lasso_native::native_socket::Verified,
        tag: &str,
    ) -> Result<(Materialization, Captured)> {
        ensure!(crate::hex(tag, 64), "invalid runtime profile tag");
        let ledger = self.runtime_ledger()?;
        let row = ledger
            .rows
            .get(tag)
            .ok_or_else(|| anyhow::anyhow!("runtime custody unknown"))?;
        ensure!(
            !row.retiring && row.binding.is_some(),
            "runtime custody unavailable"
        );
        let mut prepared = self.reopen_prepared_profile(&row.profile)?;
        self.runtime_prepared(&mut prepared)?;
        let captured = channel
            .capture(tag)
            .map_err(|_| anyhow::anyhow!("fresh runtime capture unavailable"))?;
        ensure!(
            row.binding.as_ref() == Some(captured.binding()),
            "runtime owner changed"
        );
        prepared.check()?;
        Ok((prepared, captured))
    }
    /// Record intent before child creation. This does not authorize execution.
    /// An intent left without a live capture remains uncertain and is not replayed.
    pub fn record_runtime_intent(&mut self, prepared: &mut Materialization) -> Result<()> {
        self.runtime_prepared(prepared)?;
        let mut ledger = self.runtime_ledger()?;
        let tag = prepared.profile.tag()?;
        ensure!(
            ledger.rows.len() < 8
                && !ledger.rows.contains_key(&tag)
                && ledger
                    .rows
                    .values()
                    .all(|row| row.binding.is_some() && !row.retiring),
            "runtime custody already recorded or full"
        );
        ledger.rows.insert(
            tag,
            Intent {
                profile: prepared.profile.clone(),
                release_fingerprint: crate::digest(prepared.envelope.payload.as_bytes()),
                binding: None,
                retiring: false,
            },
        );
        self.runtime_write(serde_json::to_value(ledger)?)
    }
    /// Accept only a live same-socket owner capture matching the prepared tag.
    /// Serialized binding metadata is never decoded into an opaque Captured.
    pub fn record_runtime_capture(
        &mut self,
        prepared: &mut Materialization,
        captured: &Captured,
    ) -> Result<()> {
        self.runtime_prepared(prepared)?;
        let mut ledger = self.runtime_ledger()?;
        let tag = prepared.profile.tag()?;
        let intent = ledger
            .rows
            .get_mut(&tag)
            .ok_or_else(|| anyhow::anyhow!("runtime intent required"))?;
        ensure!(
            intent.binding.is_none()
                && !intent.retiring
                && intent.profile.encoded()? == prepared.profile.encoded()?
                && intent.release_fingerprint
                    == crate::digest(prepared.envelope.payload.as_bytes())
                && captured.binding().artifact_tag.as_deref() == Some(tag.as_str()),
            "runtime capture mismatch or duplicate"
        );
        intent.binding = Some(captured.binding().clone());
        self.runtime_write(serde_json::to_value(ledger)?)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetirePhase {
    Intent,
    Fenced,
    PayloadRemoved,
    Committed,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Retired {
    pub profile_tag: String,
    pub removed_payloads: usize,
    pub residual_directory: Option<std::path::PathBuf>,
}
impl Store {
    /// Exact owned cleanup only. No caller path, recursive deletion, PID adoption
    /// or reconstruction of a capture from persisted metadata is accepted.
    pub fn retire_runtime(
        &mut self,
        prepared: &mut Materialization,
        captured: &Captured,
    ) -> Result<Retired> {
        self.retire_runtime_observed(prepared, captured, |_| {})
    }
    pub fn retire_runtime_observed(
        &mut self,
        prepared: &mut Materialization,
        captured: &Captured,
        mut observed: impl FnMut(RetirePhase),
    ) -> Result<Retired> {
        self.runtime_prepared(prepared)?;
        let mut ledger = self.runtime_ledger()?;
        let tag = prepared.profile.tag()?;
        let row = ledger
            .rows
            .get_mut(&tag)
            .ok_or_else(|| anyhow::anyhow!("runtime capture required"))?;
        ensure!(
            !row.retiring
                && row.binding.as_ref() == Some(captured.binding())
                && row.profile.encoded()? == prepared.profile.encoded()?,
            "runtime retirement binding changed"
        );
        ensure!(
            captured
                .bound_stopped()
                .map_err(|_| anyhow::anyhow!("captured stop refused"))?,
            "captured runtime not stopped"
        );
        let remaining_preparations = self.without_prepared_profile(&prepared.profile)?;
        row.retiring = true;
        self.runtime_write(serde_json::to_value(&ledger)?)?;
        observed(RetirePhase::Intent);
        drop(prepared.guard.take());
        let mut fence = lasso_state::ArtifactRetirement::acquire(prepared.profile.clone())?;
        prepared.check_payload()?;
        ensure!(
            captured
                .bound_stopped()
                .map_err(|_| anyhow::anyhow!("captured stop recheck refused"))?,
            "captured runtime changed"
        );
        self.retained_archive(&prepared.release.sha256)?;
        fence.mark_retired()?;
        fence.check_retired()?;
        observed(RetirePhase::Fenced);
        prepared.check_payload()?;
        // Required on Windows before unlinking deny-delete held payload files.
        prepared.held.clear();
        for (name, id) in &prepared.identities {
            fence.check_retired()?;
            prepared
                .files
                .remove_runtime_member(name, id, &prepared.release.files[name])?;
        }
        fence.check_retired()?;
        observed(RetirePhase::PayloadRemoved);
        fence.check_retired()?;
        ensure!(
            prepared.files.inventory()? == vec![".bundle-lifetime.json"],
            "late retirement member retained"
        );
        #[cfg(unix)]
        {
            fence.remove_retired_marker()?;
            prepared.files.remove_empty_runtime_directory()?;
            self.lease.files.sync()?;
        }
        let residual_directory = if cfg!(windows) {
            Some(prepared.profile.directory().to_path_buf())
        } else {
            None
        };
        ledger.rows.remove(&tag);
        self.persist_documents(vec![
            lasso_state::Change::put(super::materialize::KEY, remaining_preparations),
            lasso_state::Change::put(KEY, serde_json::to_value(ledger)?),
        ])?;
        observed(RetirePhase::Committed);
        Ok(Retired {
            profile_tag: tag,
            removed_payloads: prepared.identities.len(),
            residual_directory,
        })
    }
}
