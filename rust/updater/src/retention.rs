//! Keep a separate custody record so the original release journal stays readable.
use super::*;
const OWNED: &str = "core-update-owned-v1";
const CAP: usize = 8;

impl Updater {
    fn owned_versions(&self) -> Result<BTreeMap<String, u64>> {
        let versions: BTreeMap<String, u64> = match self.workspace.read(OWNED)? {
            Some(value) => serde_json::from_value(value)?,
            None => BTreeMap::new(),
        };
        ensure!(
            versions.len() <= CAP
                && versions
                    .iter()
                    .all(|(key, size)| hex(key, 64) && *size > 0 && *size <= MAX),
            "invalid version custody"
        );
        Ok(versions)
    }
    fn save_versions(&mut self, versions: &BTreeMap<String, u64>) -> Result<()> {
        ensure!(!self.blocked, "reopen update store");
        self.blocked = true;
        self.revision = self.workspace.commit(
            self.revision,
            vec![Change::put(OWNED, serde_json::to_value(versions)?)],
        )?;
        self.blocked = false;
        Ok(())
    }
    pub(super) fn remember(&mut self, r: &Release) -> Result<()> {
        let mut versions = self.owned_versions()?;
        versions.insert(r.sha256.clone(), r.size);
        ensure!(versions.len() <= CAP, "version retention capacity");
        self.save_versions(&versions)
    }
    // Sweep only before staging a newer offer, after its sequence is durable.
    // That makes every unprotected staged version ineligible for activation.
    pub(super) fn reserve_version(&mut self, wanted: &Release) -> Result<()> {
        ensure!(
            !self.blocked && self.journal.trial.is_none(),
            "pending recovery"
        );
        ensure!(
            fs::symlink_metadata(&self.base)?.is_dir(),
            "redirected version root"
        );
        let mut keep = BTreeSet::from([wanted.sha256.clone()]);
        for envelope in [&self.journal.active, &self.journal.previous]
            .into_iter()
            .flatten()
        {
            // Even a revoked fallback stays protected until explicitly replaced.
            let r: Release =
                serde_json::from_value(decode_bounded_json(envelope.payload.as_bytes())?)?;
            ensure!(hex(&r.sha256, 64), "invalid version reference");
            keep.insert(r.sha256);
        }
        let mut versions = self.owned_versions()?;
        let count = versions.len();
        versions.retain(|digest, size| {
            if keep.contains(digest) {
                return true;
            }
            let path = self
                .base
                .join(format!("{digest}{}", std::env::consts::EXE_SUFFIX));
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(error) => return error.kind() != std::io::ErrorKind::NotFound,
            };
            if !meta.is_file() || meta.len() != *size {
                return true;
            }
            let Ok(file) = fs::File::open(&path) else {
                return true;
            };
            let mut hasher = Sha256::new();
            if !matches!(std::io::copy(&mut file.take(*size+1),&mut hasher),Ok(n) if n==*size)
                || format!("{:x}", hasher.finalize()) != *digest
            {
                return true;
            }
            fs::remove_file(path).is_err()
        });
        if versions.len() != count {
            #[cfg(unix)]
            fs::File::open(&self.base)?.sync_all()?;
            self.save_versions(&versions)?;
        }
        ensure!(
            versions.len() < CAP || versions.contains_key(&wanted.sha256),
            "version retention capacity"
        );
        Ok(())
    }
}
