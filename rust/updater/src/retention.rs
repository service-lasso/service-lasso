//! Keep a separate custody record so the original release journal stays readable.
use super::*;
const OWNED: &str = "core-update-owned-v1";
const CAP: usize = 8;
const INCOMING: &str = "core-update-incoming-v1";

impl Updater {
    // Persist the unpredictable private temporary name before creating it.
    // A crash never relies on TempPath::drop for recovery.
    pub(super) fn begin_stage(&mut self) -> Result<tempfile::NamedTempFile> {
        use ring::rand::{SecureRandom, SystemRandom};
        self.clear_stage()?;
        let mut nonce = [0u8; 16];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| anyhow::anyhow!("staging entropy unavailable"))?;
        let id = format!("{:032x}", u128::from_be_bytes(nonce));
        let path = self.base.join(format!(".incoming-{id}"));
        ensure!(
            matches!(fs::symlink_metadata(&path),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
            "occupied staging slot"
        );
        self.blocked = true;
        self.revision = self.workspace.commit(
            self.revision,
            vec![Change::put(INCOMING, serde_json::json!({"id":id}))],
        )?;
        self.blocked = false;
        let f = fs::OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)?;
        Ok(tempfile::NamedTempFile::from_parts(
            f,
            tempfile::TempPath::try_from_path(path)?,
        ))
    }
    pub(super) fn clear_stage(&mut self) -> Result<()> {
        ensure!(
            !self.blocked && fs::symlink_metadata(&self.base)?.is_dir(),
            "staging unavailable"
        );
        let Some(record) = self.workspace.read(INCOMING)? else {
            return Ok(());
        };
        let id = record["id"]
            .as_str()
            .filter(|s| hex(s, 32))
            .context("invalid staging intent")?;
        let path = self.base.join(format!(".incoming-{id}"));
        match fs::symlink_metadata(&path) {
            Ok(m) => {
                ensure!(
                    m.is_file() && m.len() <= MAX + 1,
                    "ambiguous staging member"
                );
                fs::remove_file(path)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        #[cfg(unix)]
        fs::File::open(&self.base)?.sync_all()?;
        self.blocked = true;
        self.revision = self
            .workspace
            .commit(self.revision, vec![Change::delete(INCOMING)])?;
        self.blocked = false;
        Ok(())
    }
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
    pub(super) fn disown(&mut self, r: &Release) -> Result<()> {
        let mut versions = self.owned_versions()?;
        versions.remove(&r.sha256);
        self.save_versions(&versions)
    }
    pub(super) fn remember(&mut self, r: &Release) -> Result<()> {
        ensure!(
            matches!(fs::symlink_metadata(self.path(r)),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
            "publication destination changed"
        );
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

#[cfg(test)]
mod tests {
    use super::*;
    fn release(data: &[u8]) -> Release {
        Release {
            product: "service-lasso-core-api".into(),
            channel: "test".into(),
            sequence: 1,
            version: "1".into(),
            source_commit: "a".repeat(40),
            repository: "service-lasso/service-lasso".into(),
            host: host(),
            state_schema: 1,
            protocol: 1,
            issued: 0,
            expires: 1,
            url: String::new(),
            size: data.len() as u64,
            sha256: digest(data),
        }
    }
    #[test]
    fn reopen_directly_after_publication() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("install");
        drop(lasso_state::create_private_workspace(&root).unwrap());
        let open = || {
            Updater::open(
                &root,
                Trust {
                    keys: BTreeMap::new(),
                    revoked: BTreeSet::new(),
                    channel: "test".into(),
                },
            )
            .unwrap()
        };
        let mut up = open();
        let r = release(b"candidate");
        let path = up.path(&r);
        let mut file = up.begin_stage().unwrap();
        file.write_all(b"candidate").unwrap();
        file.as_file().sync_all().unwrap();
        up.remember(&r).unwrap();
        file.persist_noclobber(&path).unwrap();
        // Simulate interruption before stage finalization. No destructor owns the published path.
        drop(up);
        let mut up = open();
        assert!(up.workspace.read(INCOMING).unwrap().is_some());
        assert_eq!(up.owned_versions().unwrap().get(&r.sha256), Some(&r.size));
        up.clear_stage().unwrap();
        assert!(path.exists());
        up.reserve_version(&release(b"later")).unwrap();
        assert!(!path.exists());
    }
}
