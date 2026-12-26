//! Optional artifact lifetime only. These leases never grant execution or auth.
use crate::{Error, Result, io};
use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt, OpenOptionsSyncExt};
use cap_std::fs::{Dir, OpenOptions};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
pub const ARTIFACT_CUSTODY_ENV: &str = "SERVICE_LASSO_BUNDLE_CUSTODY";
const NAME: &str = ".bundle-lifetime.json";
const SCOPE: &str = "service-lasso.bundle-lifetime-only.v1";
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    device: u64,
    inode: u64,
}
fn directory_id(dir: &Dir) -> Result<Identity> {
    use cap_fs_ext::MetadataExt;
    let meta = dir.dir_metadata()?;
    Ok(Identity {
        device: meta.dev(),
        inode: meta.ino(),
    })
}
fn file_id(file: &File) -> Result<Identity> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata()?;
        Ok(Identity {
            device: meta.dev(),
            inode: meta.ino(),
        })
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let info = unsafe { info.assume_init() };
        Ok(Identity {
            device: u64::from(info.dwVolumeSerialNumber),
            inode: u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow),
        })
    }
}
fn hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn lock_error(error: std::io::Error) -> Error {
    if error.kind() == std::io::ErrorKind::WouldBlock
        || error.raw_os_error() == fs2::lock_contended_error().raw_os_error()
    {
        Error::Busy
    } else {
        Error::Io(error)
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ArtifactProfile {
    schema_version: u8,
    scope: String,
    directory: PathBuf,
    directory_identity: Identity,
    lease_identity: Identity,
    nonce: String,
    release_fingerprint: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Marker {
    schema_version: u8,
    scope: String,
    nonce: String,
    release_fingerprint: String,
    retired: bool,
}
impl ArtifactProfile {
    /// Exclusively create one private control directory below an already-held
    /// parent. The caller records creation intent first and owns any unknown
    /// interruption; an existing directory is never adopted or removed here.
    pub fn create(
        parent: &Dir,
        path: &Path,
        name: &str,
        nonce: &str,
        release: &str,
    ) -> Result<Self> {
        if !io::safe_name(name)
            || !hex(nonce)
            || !hex(release)
            || !path.is_absolute()
            || path.file_name() != Some(std::ffi::OsStr::new(name))
        {
            return Err(Error::UnsafePath);
        }
        let named = io::root(path.parent().ok_or(Error::UnsafePath)?)?;
        if !io::same(&parent.dir_metadata()?, &named.dir_metadata()?) {
            return Err(Error::UnsafePath);
        }
        private(&parent.try_clone()?.into_std_file())?;
        let dir = io::new_directory(parent, std::ffi::OsStr::new(name))?;
        let marker = Marker {
            schema_version: 1,
            scope: SCOPE.into(),
            nonce: nonce.into(),
            release_fingerprint: release.into(),
            retired: false,
        };
        io::write_new(
            &dir,
            NAME,
            &serde_json::to_vec(&marker).map_err(|_| Error::Corrupt)?,
        )?;
        let file = io::open(&dir, NAME, false)?.into_std();
        let profile = Self {
            schema_version: 1,
            scope: SCOPE.into(),
            directory: path.into(),
            directory_identity: directory_id(&dir)?,
            lease_identity: file_id(&file)?,
            nonce: nonce.into(),
            release_fingerprint: release.into(),
        };
        profile.names(&dir, &file)?;
        io::sync_dir(&dir)?;
        io::sync_dir(parent)?;
        Ok(profile)
    }
    fn valid(&self) -> Result<()> {
        if self.schema_version != 1
            || self.scope != SCOPE
            || !self.directory.is_absolute()
            || !hex(&self.nonce)
            || !hex(&self.release_fingerprint)
        {
            return Err(Error::Corrupt);
        }
        Ok(())
    }
    pub fn encoded(&self) -> Result<String> {
        self.valid()?;
        let data = serde_json::to_string(self).map_err(|_| Error::Corrupt)?;
        if data.len() > 8192 {
            return Err(Error::Corrupt);
        }
        Ok(data)
    }
    pub fn directory(&self) -> &Path {
        &self.directory
    }
    pub fn release_fingerprint(&self) -> &str {
        &self.release_fingerprint
    }
    pub fn tag(&self) -> Result<String> {
        Ok(format!("{:x}", Sha256::digest(self.encoded()?.as_bytes())))
    }
    fn names(&self, dir: &Dir, file: &File) -> Result<()> {
        self.valid()?;
        if directory_id(&io::root(&self.directory)?)? != self.directory_identity
            || directory_id(dir)? != self.directory_identity
            || file_id(file)? != self.lease_identity
        {
            return Err(Error::UnsafePath);
        }
        private(&dir.try_clone()?.into_std_file())?;
        private(file)?;
        if file_id(&io::open(dir, NAME, false)?.into_std())? != self.lease_identity {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }
    fn open(&self, write: bool) -> Result<(Dir, File)> {
        self.valid()?;
        let dir = io::root(&self.directory)?;
        let file = if write {
            let mut options = OpenOptions::new();
            options
                .read(true)
                .write(true)
                .follow(FollowSymlinks::No)
                .nonblock(true);
            let file = dir.open_with(NAME, &options)?;
            if !io::regular(&file.metadata()?)
                || !io::same(&file.metadata()?, &dir.symlink_metadata(NAME)?)
            {
                return Err(Error::UnsafePath);
            }
            file.into_std()
        } else {
            io::open(&dir, NAME, false)?.into_std()
        };
        self.names(&dir, &file)?;
        Ok((dir, file))
    }
    fn marker(&self, file: &mut File) -> Result<Marker> {
        file.seek(SeekFrom::Start(0))?;
        let mut bytes = Vec::new();
        file.take(4097).read_to_end(&mut bytes)?;
        if bytes.len() > 4096 {
            return Err(Error::Corrupt);
        }
        let marker: Marker = serde_json::from_value(crate::decode_bounded_json(&bytes)?)
            .map_err(|_| Error::Corrupt)?;
        if marker.schema_version != 1
            || marker.scope != SCOPE
            || marker.nonce != self.nonce
            || marker.release_fingerprint != self.release_fingerprint
        {
            return Err(Error::Corrupt);
        }
        Ok(marker)
    }
}
fn private(file: &File) -> Result<()> {
    io::owner(file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if file.metadata()?.mode() & 0o077 != 0 {
            return Err(Error::Owner);
        }
    }
    Ok(())
}
/// Hold for the entire process lifetime, before runtime effects. Absence preserves
/// the normal source workflow; a present stale profile is never silently ignored.
pub struct ArtifactGuard {
    profile: ArtifactProfile,
    dir: Dir,
    file: File,
}
impl ArtifactGuard {
    pub fn from_env() -> Result<Option<Self>> {
        let Some(raw) = std::env::var_os(ARTIFACT_CUSTODY_ENV) else {
            if env!("LASSO_ARTIFACT_CUSTODY_REQUIRED") == "1" {
                return Err(Error::ArtifactCustody);
            }
            return Ok(None);
        };
        let raw = raw.to_str().ok_or(Error::Corrupt)?;
        if raw.len() > 8192 {
            return Err(Error::Corrupt);
        }
        let profile = serde_json::from_value(crate::decode_bounded_json(raw.as_bytes())?)
            .map_err(|_| Error::Corrupt)?;
        Self::acquire(profile).map(Some)
    }
    pub fn acquire(profile: ArtifactProfile) -> Result<Self> {
        let (dir, file) = profile.open(false)?;
        FileExt::try_lock_shared(&file).map_err(lock_error)?;
        let mut guard = Self { profile, dir, file };
        guard.check()?;
        Ok(guard)
    }
    pub fn check(&mut self) -> Result<()> {
        self.profile.names(&self.dir, &self.file)?;
        if self.profile.marker(&mut self.file)?.retired {
            return Err(Error::Corrupt);
        }
        Ok(())
    }
    pub fn tag(&self) -> Result<String> {
        self.profile.tag()
    }
}
/// Only a necessary lifetime check. The caller must still prove exact bytes,
/// bound stopped runtime and journal authority before marking or deleting a slot.
pub struct ArtifactRetirement {
    profile: ArtifactProfile,
    dir: Dir,
    file: File,
}
impl ArtifactRetirement {
    pub fn acquire(profile: ArtifactProfile) -> Result<Self> {
        let (dir, mut file) = profile.open(true)?;
        FileExt::try_lock_exclusive(&file).map_err(lock_error)?;
        profile.names(&dir, &file)?;
        profile.marker(&mut file)?;
        Ok(Self { profile, dir, file })
    }
    pub fn mark_retired(&mut self) -> Result<()> {
        self.profile.names(&self.dir, &self.file)?;
        let mut marker = self.profile.marker(&mut self.file)?;
        marker.retired = true;
        let bytes = serde_json::to_vec(&marker).map_err(|_| Error::Corrupt)?;
        self.file.seek(SeekFrom::Start(0))?;
        self.file.set_len(0)?;
        self.file.write_all(&bytes)?;
        self.file.sync_all()?;
        self.profile.names(&self.dir, &self.file)?;
        io::sync_dir(&self.dir)
    }
}

impl ArtifactRetirement {
    pub fn check_retired(&mut self) -> Result<()> {
        self.profile.names(&self.dir, &self.file)?;
        if !self.profile.marker(&mut self.file)?.retired {
            return Err(Error::ArtifactCustody);
        }
        Ok(())
    }
    /// Unix only: remove the exact retired marker after known payload removal.
    /// Windows retains this fence and its private directory as reported residue.
    #[cfg(unix)]
    pub fn remove_retired_marker(&mut self) -> Result<()> {
        self.check_retired()?;
        let mut entries = self.dir.entries()?;
        if entries
            .next()
            .transpose()?
            .is_none_or(|entry| entry.file_name() != NAME)
            || entries.next().is_some()
        {
            return Err(Error::UnsafePath);
        }
        self.check_retired()?;
        io::remove(&self.dir, NAME)?;
        io::sync_dir(&self.dir)
    }
}

#[cfg(all(test, unix))]
mod retirement_tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, ArtifactProfile) {
        let root = tempfile::tempdir().unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let parent = Dir::open_ambient_dir(root.path(), cap_std::ambient_authority()).unwrap();
        let profile = ArtifactProfile::create(
            &parent,
            &root.path().join("slot"),
            "slot",
            &"a".repeat(64),
            &"b".repeat(64),
        )
        .unwrap();
        (root, profile)
    }
    #[test]
    fn marker_removal_requires_retired_exact_empty_slot() {
        let (root, profile) = fixture();
        let mut fence = ArtifactRetirement::acquire(profile.clone()).unwrap();
        assert!(fence.remove_retired_marker().is_err());
        fence.mark_retired().unwrap();
        let unknown = root.path().join("slot/unknown");
        std::fs::write(&unknown, b"retained unknown bytes").unwrap();
        assert!(fence.remove_retired_marker().is_err());
        assert_eq!(std::fs::read(&unknown).unwrap(), b"retained unknown bytes");
        assert!(root.path().join("slot/.bundle-lifetime.json").exists());
        std::fs::remove_file(unknown).unwrap();
        fence.remove_retired_marker().unwrap();
        assert!(!root.path().join("slot/.bundle-lifetime.json").exists());
        assert!(ArtifactGuard::acquire(profile).is_err());
    }
    #[test]
    fn substituted_directory_preserves_both_objects() {
        let (root, profile) = fixture();
        let mut fence = ArtifactRetirement::acquire(profile).unwrap();
        fence.mark_retired().unwrap();
        std::fs::rename(root.path().join("slot"), root.path().join("retained")).unwrap();
        std::fs::create_dir(root.path().join("slot")).unwrap();
        assert!(fence.remove_retired_marker().is_err());
        assert!(root.path().join("retained/.bundle-lifetime.json").exists());
        assert!(root.path().join("slot").is_dir());
    }
}
