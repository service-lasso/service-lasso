//! Generated-root observation custody only. Never a production release reader.
use anyhow::{Result, ensure};
use lasso_native::{
    release_assets::ChecksumFile,
    release_report::{Manifest, Observation},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::CString,
    fs::{File, Metadata},
    io::{Read, Seek, SeekFrom},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Path, PathBuf},
};
const TEXT: usize = 4 * 1024 * 1024;
const MARKER: &str = "RELEASE-OBSERVATION-QUALIFICATION";
#[derive(Clone, PartialEq, Eq)]
struct Stamp(u64, u64, u64, u32, u32, u32, u64, i64, i64, i64, i64);
fn stamp(m: &Metadata) -> Stamp {
    Stamp(
        m.dev(),
        m.ino(),
        m.nlink(),
        m.mode(),
        m.uid(),
        m.gid(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    )
}
fn owned(m: &Metadata, directory: bool) -> Result<Stamp> {
    ensure!(
        m.uid() == unsafe { libc::geteuid() }
            && m.mode() & 0o7777 == if directory { 0o700 } else { 0o600 }
            && if directory {
                m.is_dir()
            } else {
                m.is_file() && m.nlink() == 1
            },
        "private regular observation required"
    );
    Ok(stamp(m))
}
fn open(parent: Option<&File>, name: &Path, directory: bool) -> std::io::Result<File> {
    let name =
        CString::new(name.as_os_str().as_bytes()).map_err(|_| std::io::ErrorKind::InvalidInput)?;
    let flags = libc::O_RDONLY
        | libc::O_CLOEXEC
        | libc::O_NOFOLLOW
        | libc::O_NONBLOCK
        | if directory { libc::O_DIRECTORY } else { 0 };
    // Names are validated before relative opens; the root is retained throughout.
    let fd = unsafe {
        libc::openat(
            parent.map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd),
            name.as_ptr(),
            flags,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // openat returned this uniquely owned descriptor.
    Ok(unsafe { File::from_raw_fd(fd) })
}
fn name(value: &str) -> Result<()> {
    ensure!(
        !value.is_empty()
            && value.len() <= 255
            && !matches!(value, "." | "..")
            && !value.ends_with(['.', ' '])
            && value
                .bytes()
                .all(|b| (0x20..=0x7e).contains(&b) && !b"<>:\"/\\|?*".contains(&b)),
        "portable observation component required"
    );
    let stem = value
        .split('.')
        .next()
        .unwrap()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    ensure!(
        !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
        ) && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()),
        "reserved observation component"
    );
    Ok(())
}
struct Held {
    file: File,
    stamp: Stamp,
    digest: Option<String>,
    text: Option<String>,
}
pub struct Reader {
    path: PathBuf,
    root: File,
    root_stamp: Stamp,
    files: BTreeMap<String, Held>,
    missing: BTreeSet<String>,
    hashed: u64,
    frame_text: usize,
}
impl Reader {
    pub fn open(path: &Path) -> Result<Self> {
        ensure!(
            path.is_absolute() && path.as_os_str().len() <= 4096 && path.canonicalize()? == path,
            "physical generated root required"
        );
        let root = open(None, path, true)?;
        let root_stamp = owned(&root.metadata()?, true)?;
        let mut reader = Self {
            path: path.into(),
            root,
            root_stamp,
            files: BTreeMap::new(),
            missing: BTreeSet::new(),
            hashed: 0,
            frame_text: 0,
        };
        ensure!(
            reader.text(MARKER, 64)? == Some("generated-release-observations-v1\n"),
            "generated observation marker required"
        );
        Ok(reader)
    }
    fn exists(&mut self, key: &str) -> Result<bool> {
        name(key)?;
        if self.files.contains_key(key) {
            return Ok(true);
        }
        if self.missing.contains(key) {
            return Ok(false);
        }
        ensure!(
            self.files.len() + self.missing.len() < 128,
            "selected name limit"
        );
        let file = match open(Some(&self.root), Path::new(key), false) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.missing.insert(key.into());
                return Ok(false);
            }
            Err(e) => return Err(e.into()),
        };
        let before = owned(&file.metadata()?, false)?;
        self.files.insert(
            key.into(),
            Held {
                file,
                stamp: before,
                digest: None,
                text: None,
            },
        );
        Ok(true)
    }
    pub(super) fn text(&mut self, key: &str, limit: usize) -> Result<Option<&str>> {
        if !self.exists(key)? {
            return Ok(None);
        }
        let held = self.files.get_mut(key).unwrap();
        ensure!(held.stamp.6 <= limit as u64, "checksum text limit");
        if held.text.is_none() {
            ensure!(
                owned(&held.file.metadata()?, false)? == held.stamp,
                "held text drift"
            );
            held.file.seek(SeekFrom::Start(0))?;
            let mut bytes = Vec::new();
            (&mut held.file)
                .take(limit as u64 + 1)
                .read_to_end(&mut bytes)?;
            ensure!(
                bytes.len() <= limit
                    && bytes.len() as u64 == held.stamp.6
                    && owned(&held.file.metadata()?, false)? == held.stamp,
                "held text drift"
            );
            held.text = Some(String::from_utf8(bytes)?);
        }
        Ok(held.text.as_deref())
    }
    fn digest(&mut self, key: &str) -> Result<Option<String>> {
        if !self.exists(key)? {
            return Ok(None);
        }
        let held = self.files.get_mut(key).unwrap();
        if held.digest.is_none() {
            ensure!(
                held.stamp.6 <= 128 * 1024 * 1024
                    && held.stamp.6 <= 512 * 1024 * 1024 - self.hashed,
                "asset byte limit"
            );
            ensure!(
                owned(&held.file.metadata()?, false)? == held.stamp,
                "held asset drift"
            );
            held.file.seek(SeekFrom::Start(0))?;
            let mut digest = Sha256::new();
            let mut size = 0u64;
            let mut buffer = [0u8; 8192];
            loop {
                let n = held.file.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                size += n as u64;
                ensure!(size <= held.stamp.6, "asset growth");
                digest.update(&buffer[..n]);
            }
            ensure!(
                size == held.stamp.6 && owned(&held.file.metadata()?, false)? == held.stamp,
                "held asset drift"
            );
            self.hashed += size;
            held.digest = Some(format!("{:x}", digest.finalize()));
        }
        Ok(held.digest.clone())
    }
    pub fn observations(&mut self, manifest: &Manifest) -> Result<(bool, Vec<Observation>)> {
        let Some(artifact) = &manifest.artifact else {
            return Ok((false, vec![]));
        };
        ensure!(
            !artifact.platforms.is_empty() && artifact.platforms.len() <= 32,
            "platform limit"
        );
        let service = self.exists("service.json")?;
        let mut observations = Vec::new();
        let mut platforms = BTreeSet::new();
        for platform in &artifact.platforms {
            ensure!(
                !platform.platform.is_empty()
                    && platform.platform.len() <= 256
                    && platforms.insert(&platform.platform),
                "ambiguous platform metadata"
            );
            let selected = lasso_native::release_names::report_name(
                platform.asset_name.as_deref(),
                platform.asset_url.as_deref(),
            )?;
            let Some(asset) = selected else {
                observations.push(Observation {
                    platform: platform.platform.clone(),
                    asset_name: None,
                    exists: false,
                    actual_sha256: None,
                    checksum_files: vec![],
                });
                continue;
            };
            name(&asset)?;
            let exists = self.exists(&asset)?;
            let mut files = Vec::new();
            if lasso_native::release_projection::direct_checksum(
                platform.checksum_value.as_deref(),
                platform.sha256.as_deref(),
            )?
            .is_none()
            {
                let named = platform
                    .checksum_asset_name
                    .as_deref()
                    .filter(|s| !s.is_empty());
                for candidate in named.into_iter().chain(["SHA256SUMS.txt", "SHA256SUMS"]) {
                    name(candidate)?;
                    let found = if self.exists(candidate)? {
                        let length = self.files[candidate].stamp.6;
                        ensure!(
                            length <= (TEXT - self.frame_text) as u64,
                            "aggregate checksum frame limit"
                        );
                        let content = self.text(candidate, TEXT)?.unwrap().to_owned();
                        self.frame_text += content.len();
                        let found =
                            lasso_native::release_projection::checksum_entry(&content, &asset)?
                                .is_some();
                        files.push(ChecksumFile {
                            name: candidate.into(),
                            content,
                        });
                        found
                    } else {
                        false
                    };
                    if found || named == Some(candidate) {
                        break;
                    }
                }
            }
            let actual = self.digest(&asset)?;
            observations.push(Observation {
                platform: platform.platform.clone(),
                asset_name: Some(asset),
                exists,
                actual_sha256: actual,
                checksum_files: files,
            });
        }
        Ok((service, observations))
    }
    pub fn verify(&self) -> Result<()> {
        ensure!(
            self.path.canonicalize()? == self.path
                && owned(&self.root.metadata()?, true)? == self.root_stamp,
            "root drift"
        );
        for (key, held) in &self.files {
            ensure!(
                owned(&held.file.metadata()?, false)? == held.stamp,
                "held file drift"
            );
            let named = open(Some(&self.root), Path::new(key), false)?;
            ensure!(
                owned(&named.metadata()?, false)? == held.stamp,
                "named file drift"
            );
        }
        for key in &self.missing {
            match open(Some(&self.root), Path::new(key), false) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                _ => anyhow::bail!("absence drift"),
            }
        }
        let named = open(None, &self.path, true)?;
        ensure!(
            owned(&named.metadata()?, true)? == self.root_stamp
                && owned(&self.root.metadata()?, true)? == self.root_stamp,
            "root identity drift"
        );
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    struct Fixture {
        _directory: tempfile::TempDir,
        path: PathBuf,
    }
    impl Fixture {
        fn path(&self) -> &Path {
            &self.path
        }
    }
    fn root() -> Fixture {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().canonicalize().unwrap().join("assets");
        std::fs::create_dir(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(path.join(MARKER), b"generated-release-observations-v1\n").unwrap();
        std::fs::set_permissions(path.join(MARKER), std::fs::Permissions::from_mode(0o600))
            .unwrap();
        Fixture {
            _directory: directory,
            path,
        }
    }

    fn payload(root: &Path) {
        std::fs::write(root.join("payload.zip"), b"original").unwrap();
        std::fs::set_permissions(
            root.join("payload.zip"),
            std::fs::Permissions::from_mode(0o600),
        )
        .unwrap();
    }
    #[test]
    fn held_bytes_mode_name_and_root_drift_refuse() {
        for mode in 0..4 {
            let root = root();
            payload(root.path());
            let mut reader = Reader::open(root.path()).unwrap();
            reader.digest("payload.zip").unwrap();
            reader.verify().unwrap();
            match mode {
                0 => std::fs::write(root.path().join("payload.zip"), b"changed").unwrap(),
                1 => std::fs::set_permissions(
                    root.path().join("payload.zip"),
                    std::fs::Permissions::from_mode(0o640),
                )
                .unwrap(),
                2 => {
                    std::fs::rename(root.path().join("payload.zip"), root.path().join("old"))
                        .unwrap();
                    payload(root.path());
                }
                _ => {
                    let moved = root._directory.path().join("original");
                    std::fs::rename(root.path(), &moved).unwrap();
                    std::fs::create_dir(root.path()).unwrap();
                }
            }
            assert!(reader.verify().is_err());
        }
    }
    #[test]
    fn raw_manifest_text_remains_bound_through_later_processing() {
        for mode in 0..3 {
            let root = root();
            let path = root.path().join("source.json");
            std::fs::write(&path, br#"{"id":"original"}"#).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            let mut reader = Reader::open(root.path()).unwrap();
            assert_eq!(
                reader.text("source.json", 4 * 1024 * 1024).unwrap(),
                Some(r#"{"id":"original"}"#)
            );
            reader.verify().unwrap();
            match mode {
                0 => std::fs::write(&path, br#"{"id":"modified"}"#).unwrap(),
                1 => {
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap()
                }
                _ => {
                    std::fs::rename(&path, root.path().join("retained-source")).unwrap();
                    std::fs::write(&path, br#"{"id":"original"}"#).unwrap();
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                        .unwrap();
                }
            }
            assert!(reader.verify().is_err());
        }
    }
    #[test]
    fn absence_and_nonportable_names_never_yield_verified_facts() {
        let root = root();
        let mut reader = Reader::open(root.path()).unwrap();
        assert!(!reader.exists("absent.zip").unwrap());
        std::fs::write(root.path().join("absent.zip"), b"new").unwrap();
        assert!(reader.verify().is_err());
        for value in [
            "..",
            "sub/file",
            "NUL.zip",
            "COM0.txt",
            "trailing.",
            "alternate:stream",
        ] {
            assert!(name(value).is_err());
        }
    }
}
