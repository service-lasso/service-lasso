//! Persist original signed archives with exact incoming inode custody.
use super::files::Identity;
use super::*;
use lasso_state::Change;
use ring::rand::{SecureRandom, SystemRandom};
use std::io::Read;
const OWNED: &str = "core-bundle-owned-v1";
const INCOMING: &str = "core-bundle-incoming-v1";
const CAP: usize = 8;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StagePhase {
    Intent,
    Created,
    Identity,
    PartialCopied,
    Copied,
    Reserved,
    Published,
    Unlinked,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Artifact {
    envelope: Envelope,
    identity: Identity,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Incoming {
    nonce: String,
    envelope: Envelope,
    identity: Option<Identity>,
    publication: bool,
}
fn destination(sha: &str) -> String {
    format!(".bundle-{sha}.tar.gz")
}
fn incoming_name(nonce: &str) -> String {
    format!(".bundle-incoming-{nonce}")
}
impl Store {
    fn owned(&self) -> Result<BTreeMap<String, Artifact>> {
        let records: BTreeMap<String, Artifact> = self
            .document(OWNED)?
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default();
        ensure!(records.len() <= CAP, "bundle retention capacity");
        for (sha, record) in &records {
            let verified = verify(&self.trust, &record.envelope, false)?;
            ensure!(
                crate::hex(sha, 64)
                    && verified.release().sha256 == *sha
                    && verified.release().sequence <= self.highest_sequence()?,
                "invalid bundle ownership"
            );
        }
        Ok(records)
    }
    /// Reconcile only byte publication. No child or runtime effect is replayed.
    pub fn recover_staging(&mut self) -> Result<()> {
        self.recover_staging_with(&mut |_| {})
    }
    fn recover_staging_with(&mut self, observed: &mut impl FnMut(StagePhase)) -> Result<()> {
        let owned = self.owned()?;
        let Some(value) = self.document(INCOMING)? else {
            return Ok(());
        };
        let incoming: Incoming = serde_json::from_value(value)?;
        ensure!(
            crate::hex(&incoming.nonce, 32),
            "invalid bundle incoming name"
        );
        let verified = verify(&self.trust, &incoming.envelope, false)?;
        let release = verified.release();
        ensure!(
            release.sequence <= self.highest_sequence()?,
            "unobserved bundle incoming record"
        );
        let name = incoming_name(&incoming.nonce);
        let exists = self.lease.files.exists(&name)?;
        let Some(id) = incoming.identity else {
            ensure!(
                !exists && !incoming.publication,
                "unknown bundle incoming custody"
            );
            return self.persist_documents(vec![Change::delete(INCOMING)]);
        };
        if !incoming.publication {
            ensure!(
                !owned.contains_key(&release.sha256),
                "unexpected bundle ownership before publication"
            );
            if exists {
                let (_, bytes) =
                    self.lease
                        .files
                        .read(&name, &id, release.size, &release.sha256, 1)?;
                inspect_archive(&verified, &bytes)?;
                self.lease.files.remove(&name, &id, release.size, 1)?;
            }
            return self.persist_documents(vec![Change::delete(INCOMING)]);
        }
        let record = owned
            .get(&release.sha256)
            .ok_or_else(|| anyhow::anyhow!("missing bundle publication custody"))?;
        ensure!(
            record.identity == id && record.envelope.payload == incoming.envelope.payload,
            "bundle publication custody changed"
        );
        let final_name = destination(&release.sha256);
        let published = self.lease.files.exists(&final_name)?;
        if !published {
            ensure!(exists, "bundle publication missing");
            let (_, bytes) = self
                .lease
                .files
                .read(&name, &id, release.size, &release.sha256, 1)?;
            inspect_archive(&verified, &bytes)?;
            self.lease.files.publish(&name, &id, &final_name)?;
            observed(StagePhase::Published);
        }
        let links = if exists { 2 } else { 1 };
        let (_, bytes) =
            self.lease
                .files
                .read(&final_name, &id, release.size, &release.sha256, links)?;
        inspect_archive(&verified, &bytes)?;
        if exists {
            self.lease.files.remove(&name, &id, release.size, 2)?;
            observed(StagePhase::Unlinked);
        }
        self.persist_documents(vec![Change::delete(INCOMING)])
    }
    /// Verify retained original bytes and every extracted file against current
    /// enrolled release authority. Mutable cache metadata never grants execution.
    pub fn retained_archive(&self, sha: &str) -> Result<(Verified, Contents)> {
        self.current()?;
        let owned = self.owned()?;
        let artifact = owned
            .get(sha)
            .ok_or_else(|| anyhow::anyhow!("bundle not retained"))?;
        let verified = verify(&self.trust, &artifact.envelope, false)?;
        let contents = self.inspect_staged(&verified)?;
        Ok((verified, contents))
    }
    pub fn inspect_staged(&self, verified: &Verified) -> Result<Contents> {
        self.current()?;
        ensure!(
            self.document(INCOMING)?.is_none(),
            "recover bundle staging first"
        );
        let verified = verify(&self.trust, verified.envelope(), false)?;
        let records = self.owned()?;
        let release = verified.release();
        let artifact = records
            .get(&release.sha256)
            .ok_or_else(|| anyhow::anyhow!("bundle not staged"))?;
        let (_, bytes) = self.lease.files.read(
            &destination(&release.sha256),
            &artifact.identity,
            release.size,
            &release.sha256,
            1,
        )?;
        inspect_archive(&verified, &bytes)
    }
    pub fn stage_archive(&mut self, envelope: &Envelope, source: impl Read) -> Result<Verified> {
        self.stage_archive_observed(envelope, source, |_| {})
    }
    /// Synchronous phase-only seam for generated external process-kill proofs.
    /// No payload, credential or caller authorization is projected to observers.
    pub fn stage_archive_observed(
        &mut self,
        envelope: &Envelope,
        source: impl Read,
        mut observed: impl FnMut(StagePhase),
    ) -> Result<Verified> {
        // Refuse invalid offers before any recovery/persistence work.
        self.inspect(envelope)?;
        self.recover_staging()?;
        let verified = self.observe(envelope)?;
        let release = verified.release();
        let mut owned = self.owned()?;
        if owned.contains_key(&release.sha256) {
            self.inspect_staged(&verified)?;
            return Ok(verified);
        }
        ensure!(
            owned.len() < CAP && !self.lease.files.exists(&destination(&release.sha256))?,
            "bundle destination unowned or full"
        );
        let mut bytes = Vec::new();
        source.take(release.size + 1).read_to_end(&mut bytes)?;
        inspect_archive(&verified, &bytes)?;
        let mut nonce = [0u8; 16];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| anyhow::anyhow!("bundle incoming entropy unavailable"))?;
        let nonce = format!("{:032x}", u128::from_be_bytes(nonce));
        let name = incoming_name(&nonce);
        ensure!(
            !self.lease.files.exists(&name)?,
            "occupied bundle incoming slot"
        );
        let mut incoming = Incoming {
            nonce,
            envelope: envelope.clone(),
            identity: None,
            publication: false,
        };
        self.persist_documents(vec![Change::put(
            INCOMING,
            serde_json::to_value(&incoming)?,
        )])?;
        observed(StagePhase::Intent);
        let (mut file, id) = self.lease.files.create(&name)?;
        observed(StagePhase::Created);
        incoming.identity = Some(id.clone());
        self.persist_documents(vec![Change::put(
            INCOMING,
            serde_json::to_value(&incoming)?,
        )])?;
        observed(StagePhase::Identity);
        let split = (bytes.len() / 2).min(65536);
        self.lease
            .files
            .write(&mut file, &name, &id, &bytes[..split])?;
        observed(StagePhase::PartialCopied);
        self.lease
            .files
            .write(&mut file, &name, &id, &bytes[split..])?;
        let (_, copied) = self
            .lease
            .files
            .read(&name, &id, release.size, &release.sha256, 1)?;
        inspect_archive(&verified, &copied)?;
        drop(file);
        observed(StagePhase::Copied);
        owned.insert(
            release.sha256.clone(),
            Artifact {
                envelope: envelope.clone(),
                identity: id,
            },
        );
        incoming.publication = true;
        self.persist_documents(vec![
            Change::put(OWNED, serde_json::to_value(&owned)?),
            Change::put(INCOMING, serde_json::to_value(&incoming)?),
        ])?;
        observed(StagePhase::Reserved);
        self.recover_staging_with(&mut observed)?;
        self.inspect_staged(&verified)?;
        Ok(verified)
    }
}
