//! Private same-volume custody. The only movable object is a verified,
//! editor-created, manifest-only service directory. No remove or overwrite.
use crate::{Error, Result, Workspace, io};
use cap_std::fs::Dir;
use sha2::{Digest, Sha256};
use std::os::unix::fs::MetadataExt;
const CUSTODY: &str = ".service-lasso-removed";
fn private(dir: &Dir) -> Result<()> {
    let file = dir.try_clone()?.into_std_file();
    io::owner(&file)?;
    if file.metadata()?.mode() & 0o077 != 0 {
        return Err(Error::Owner);
    }
    Ok(())
}
fn stamp(dir: &Dir) -> Result<String> {
    private(dir)?;
    let mut entries = dir.entries()?;
    if entries
        .next()
        .transpose()?
        .is_none_or(|e| e.file_name() != "service.json")
        || entries.next().is_some()
    {
        return Err(Error::UnsafePath);
    }
    let meta = dir.symlink_metadata("service.json")?;
    if !io::regular(&meta) {
        return Err(Error::UnsafePath);
    }
    let mut hash = Sha256::new();
    io::hash_identity(&mut hash, &dir.dir_metadata()?);
    io::hash_identity(&mut hash, &meta);
    hash.update(io::read_private(dir, "service.json")?.ok_or(Error::Corrupt)?);
    if !io::same(&meta, &dir.symlink_metadata("service.json")?) {
        return Err(Error::UnsafePath);
    }
    Ok(format!("{:x}", hash.finalize()))
}
impl Workspace {
    pub fn detachable_identity(&self, id: &str) -> Result<String> {
        if id.starts_with(['@', '.']) || id == "echo-service" {
            return Err(Error::UnsafePath);
        }
        self.catalog_marker(false)?;
        let held = self.catalog_directory(id, false)?;
        if held.try_clone()?.into_std_file().metadata()?.dev()
            != self.root.try_clone()?.into_std_file().metadata()?.dev()
        {
            return Err(Error::UnsafePath);
        }
        let result = stamp(&held)?;
        self.catalog_identity(id, &held)?;
        Ok(result)
    }
    pub fn detach_registration(&self, id: &str, approved: &str, slot: &str) -> Result<()> {
        if slot.len() != 64
            || !slot.bytes().all(|b| b.is_ascii_hexdigit())
            || self.detachable_identity(id)? != approved
        {
            return Err(Error::UnsafePath);
        }
        let vault = io::child(&self.root, CUSTODY, true)?;
        private(&vault)?;
        let name = format!("service-{slot}");
        let target = io::new_directory(&vault, name.as_ref())?;
        private(&target)?;
        io::sync_dir(&vault)?;
        io::sync_dir(&self.root)?;
        if self.detachable_identity(id)? != approved
            || !io::same(
                &vault.dir_metadata()?,
                &io::child(&self.root, CUSTODY, false)?.dir_metadata()?,
            )
            || !io::same(
                &target.dir_metadata()?,
                &io::child(&vault, &name, false)?.dir_metadata()?,
            )
            || target.entries()?.next().is_some()
        {
            return Err(Error::UnsafePath);
        }
        self.root.rename(id, &target, "service")?;
        io::sync_dir(&target)?;
        io::sync_dir(&self.root)?;
        self.verify()?;
        let current = io::child(&self.root, CUSTODY, false)?;
        private(&current)?;
        let slot = io::child(&current, &name, false)?;
        private(&slot)?;
        if !io::same(&slot.dir_metadata()?, &target.dir_metadata()?)
            || stamp(&io::child(&slot, "service", false)?)? != approved
        {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }
}
