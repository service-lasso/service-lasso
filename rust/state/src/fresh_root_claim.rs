//! Unwired Linux-only claim observation, not workspace or client admission.
#[cfg(target_os = "linux")]
use crate::io;
use crate::{Error, Result};
use cap_std::fs::Dir;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

/// A claim on an already held directory. No product caller may use this as
/// authority to initialize, classify, or mutate a workspace.
pub struct FreshRootClaim {
    #[cfg(target_os = "linux")]
    root: Dir,
    #[cfg(target_os = "linux")]
    path: PathBuf,
    #[cfg(target_os = "linux")]
    lock: std::fs::File,
}

impl FreshRootClaim {
    /// Take a nonblocking claim on an independently reopened directory file.
    /// The absolute path is only a named revalidation input, never authority.
    pub fn try_acquire(root: &Dir, path: &Path) -> Result<Self> {
        #[cfg(target_os = "linux")]
        {
            use fs2::FileExt;
            let lock = root.open(".")?.into_std();
            let candidate = Self {
                root: root.try_clone()?,
                path: path.to_path_buf(),
                lock,
            };
            candidate.verify()?;
            FileExt::try_lock_exclusive(&candidate.lock)?;
            candidate.verify()?;
            Ok(candidate)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (root, path);
            Err(Error::Unsupported)
        }
    }

    /// Revalidate the caller-held capability, named root, and locked file.
    pub fn verify(&self) -> Result<()> {
        #[cfg(target_os = "linux")]
        {
            use cap_fs_ext::MetadataExt;
            let named = io::root(&self.path)?;
            let locked = Dir::from_std_file(self.lock.try_clone()?);
            io::owner(&self.lock)?;
            let root_meta = self.root.dir_metadata()?;
            let name_meta = named.dir_metadata()?;
            let lock_meta = locked.dir_metadata()?;
            if root_meta.ino() == 0
                || name_meta.ino() == 0
                || lock_meta.ino() == 0
                || !io::same(&root_meta, &name_meta)
                || !io::same(&root_meta, &lock_meta)
            {
                return Err(Error::UnsafePath);
            }
            Ok(())
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(Error::Unsupported)
        }
    }

    /// Report verified explicit release. Drop only closes the file and cannot
    /// report whether the named directory remained unchanged.
    pub fn release(self) -> Result<()> {
        #[cfg(target_os = "linux")]
        {
            use fs2::FileExt;
            self.verify()?;
            FileExt::unlock(&self.lock)?;
            self.verify()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(Error::Unsupported)
        }
    }
}
