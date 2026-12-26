//! Exclusive first identity creation for a leased, pristine generated profile.
use crate::{BrokerSetupState, Error, Result, Workspace, io};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

impl Workspace {
    pub fn verify_enrolled_broker_directory(&self, directory: &std::path::Path) -> Result<()> {
        if directory != self.path.join(".service-lasso/secretsbroker")
            || self.broker_setup_state()? != BrokerSetupState::Initialized
        {
            return Err(Error::Corrupt);
        }
        Ok(())
    }

    /// Verify the supervisor's private read against the exact leased directory,
    /// protected envelope and enrolled metadata. Never return credential bytes.
    pub fn verify_enrolled_broker_file(
        &self,
        directory: &std::path::Path,
        bytes: &[u8],
    ) -> Result<()> {
        self.verify_enrolled_broker_directory(directory)?;
        let service = io::child(&self.root, ".service-lasso", false)?;
        let broker = io::child(&service, "secretsbroker", false)?;
        let mut protected =
            io::read_private(&broker, "runtime-credentials.json")?.ok_or(Error::Corrupt)?;
        let matches = Sha256::digest(&protected) == Sha256::digest(bytes);
        protected.fill(0);
        if !matches || self.broker_setup_state()? != BrokerSetupState::Initialized {
            return Err(Error::Corrupt);
        }
        Ok(())
    }

    /// The trusted supervisor supplies three independently generated secrets.
    /// There is deliberately no open-or-replace path or credential read API.
    pub fn create_broker_identity(
        &self,
        created: &str,
        secrets: [&str; 3],
    ) -> Result<(PathBuf, PathBuf)> {
        if self.broker_setup_state()? != BrokerSetupState::Fresh {
            return Err(Error::Corrupt);
        }
        let [api, signing, master] = secrets;
        if created.is_empty()
            || created.len() > 64
            || !created.is_ascii()
            || api == signing
            || api == master
            || signing == master
            || secrets.iter().any(|s| {
                s.len() != 43
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            })
        {
            return Err(Error::Corrupt);
        }
        let root = self.path.to_str().ok_or(Error::UnsafePath)?;
        let id = format!("slw_{:x}", Sha256::digest(root.to_lowercase().as_bytes()));
        let id = &id[..28];
        let directory = self.path.join(".service-lasso/secretsbroker");
        let mut socket =
            std::env::temp_dir().join(format!("service-lasso-secretsbroker-{id}.sock"));
        if socket.as_os_str().as_encoded_bytes().len() > 100 {
            socket = format!("/tmp/service-lasso-sb-{id}.sock").into();
        }
        if !socket.is_absolute()
            || socket.to_str().is_none()
            || !matches!(socket.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
        {
            return Err(Error::UnsafePath);
        }
        let payload = json!({"version":1,"workspaceId":id,"createdAt":created,
            "apiToken":api,"launchSigningKey":signing,"masterKey":master,
            "transport":{"kind":"unix-socket","socketPath":socket},
            "transportBinding":{"kind":"unix-uid","subject":unsafe {libc::geteuid()}.to_string()},
            "storePath":directory.join("store.json"),"auditPath":directory.join("audit.jsonl"),
            "eventsPath":directory.join("events.jsonl"),"wrapperPath":directory.join("master-key-wrapper.json")});
        let mut bytes = serde_json::to_vec(
            &json!({"version":1,"protection":"owner-only-file","payload":payload}),
        )
        .map_err(|_| Error::Corrupt)?;
        let service = io::child(&self.root, ".service-lasso", false)?;
        let held = io::new_directory(&service, "secretsbroker".as_ref())?;
        let written = io::write_new(&held, "runtime-credentials.json", &bytes);
        bytes.fill(0);
        written?;
        self.verify()?;
        let named = io::child(&service, "secretsbroker", false)?;
        if !io::same(&held.dir_metadata()?, &named.dir_metadata()?) {
            return Err(Error::UnsafePath);
        }
        let presence = self.broker_runtime_presence()?;
        if !presence.credentials_present || presence.protected_store_present {
            return Err(Error::Corrupt);
        }
        Ok((directory, socket))
    }
}

#[cfg(test)]
mod tests {
    use crate::{Workspace, create_broker_workspace};
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };
    fn create(w: &Workspace) -> bool {
        w.create_broker_identity(
            "2026-12-26T00:00:00Z",
            [&"A".repeat(43), &"B".repeat(43), &"C".repeat(43)],
        )
        .is_ok()
    }
    #[test]
    fn exclusive_private_creation_and_interruption() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        let w = create_broker_workspace(&root).unwrap();
        let path = root.join(".service-lasso/secretsbroker/runtime-credentials.json");
        assert!(
            w.create_broker_identity("time", [&"A".repeat(43); 3])
                .is_err()
        );
        assert!(!path.parent().unwrap().exists());
        assert!(create(&w));
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let prior = fs::read(&path).unwrap();
        assert!(w.broker_setup_state().is_err());
        assert!(!create(&w));
        drop(w);
        let w = Workspace::open(&root).unwrap();
        assert!(!create(&w));
        assert_eq!(prior, fs::read(&path).unwrap());
    }
    #[test]
    fn no_ordinary_roots_or_preexisting_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let ordinary = crate::create_private_workspace(tmp.path().join("ordinary")).unwrap();
        assert!(!create(&ordinary));
        for redirected in [true, false] {
            let root = tmp.path().join(redirected.to_string());
            let w = create_broker_workspace(&root).unwrap();
            let path = root.join(".service-lasso/secretsbroker");
            let target = tmp.path().join("other");
            if redirected {
                fs::create_dir(&target).unwrap();
                symlink(&target, &path).unwrap();
            } else {
                fs::create_dir(&path).unwrap();
            }
            assert!(!create(&w));
            assert!(fs::read_dir(path).unwrap().next().is_none());
        }
    }
}
