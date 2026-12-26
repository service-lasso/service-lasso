//! The installed generation chain only. No implicit installation or trust writes.
use super::*;
use crate::localcert::{ARCHIVE, IsolatedStore, TOOL};
use std::os::unix::fs::MetadataExt;

const ID: &str = "@localcert";
const STEP: &str = "generate-key-cert";
const DECLARED: &[u8] = include_bytes!("../../../../../services/@localcert/service.json");
impl Runtime {
    fn installed_cert_tool(&self) -> Result<PathBuf> {
        self.broker_effect_allowed()?;
        self.validate_current()?;
        ensure!(
            !self.blocked
                && !self.running(ID)
                && !self.saved.desired.contains(ID)
                && !self.retry.contains_key(ID)
                && !self.command_occupies_service(ID)
                && self.setup_task.is_none()
                && !self.restart_doctor_busy(),
            "provider occupied"
        );
        let m = self
            .inventory
            .services
            .get(ID)
            .context("missing localcert")?;
        ensure!(
            serde_json::from_slice::<V>(DECLARED)? == *m
                && fs::read(self.inventory.root.join(ID).join("service.json"))? == DECLARED
                && self.saved.installed.get(ID).map(String::as_str) == Some(ARCHIVE)
                && self.saved.selections.get(ID) == Some(&selection_id(m)?),
            "unapproved localcert installation"
        );
        let r = self.acquire(ID, true)?;
        let p = r.command.with_file_name("mkcert");
        let md = fs::symlink_metadata(&p)?;
        ensure!(
            r.reused
                && r.sha256 == ARCHIVE
                && r.files.get("mkcert").map(String::as_str) == Some(TOOL)
                && p.canonicalize()? == p
                && p.starts_with(self.base.join("artifacts"))
                && md.is_file()
                && md.nlink() == 1
                && md.mode() & 0o7022 == 0
                && md.mode() & 0o100 != 0
                && md.len() <= 67108864
                && format!("{:x}", Sha256::digest(fs::read(&p)?)) == TOOL,
            "installed tool changed"
        );
        Ok(p)
    }
    pub(super) fn certificate_binding(&self, step: &str) -> Result<String> {
        ensure!(step == STEP, "only complete private generation");
        crate::localcert::admit(DECLARED, step)?;
        let tool = self.installed_cert_tool()?;
        ensure!(
            !self.saved.data_paths.contains_key(ID)
                && matches!(fs::symlink_metadata(self.run_path(ID)),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
            "fresh store required"
        );
        Ok(format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                "guarded-localcert-v1",
                &self.inventory.digest,
                ID,
                step,
                ARCHIVE,
                TOOL,
                tool
            ))?)
        ))
    }
    pub(super) fn apply_certificate(&mut self, step: &str, binding: &str) -> Result<()> {
        ensure!(
            self.certificate_binding(step)? == binding,
            "changed certificate inputs"
        );
        // Never expand the provider PATH or trust-store environment for this profile.
        let cfg = Config::with_root(&json!({"id":ID}), Some(&self.run_path(ID)))?;
        self.persist("setup_reserved", Some(ID))?;
        let cwd = self.materialize(ID, &cfg)?;
        let data = cwd.join("data");
        let identity = fs::symlink_metadata(&data)?;
        ensure!(fs::read_dir(&data)?.next().is_none(), "fresh data required");
        IsolatedStore::installed(&cwd.join(".state"), &data, &self.custodian, || {
            self.verify_run(ID, &cfg)?;
            let m = fs::symlink_metadata(&data)?;
            ensure!(
                (m.dev(), m.ino()) == (identity.dev(), identity.ino())
                    && fs::read_dir(&data)?.next().is_none(),
                "data changed"
            );
            self.installed_cert_tool()
        })?;
        self.persist("setup_completed", Some(ID))
    }
}
