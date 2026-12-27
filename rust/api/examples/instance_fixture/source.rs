//! Explicit marked generated source only. No account-home or live workspace constructor.
use anyhow::{Result, ensure};
use rustix::fs::{Mode, OFlags, open, openat};
use std::{
    fs::{self, File, Metadata},
    os::unix::fs::{FileExt, MetadataExt},
    path::{Path, PathBuf},
};
const MARKER: &[u8] = b"service-lasso-instance-registry-fixture.v1\n";
const LIMIT: usize = 4 * 1024 * 1024;
#[derive(PartialEq, Eq)]
struct Stamp(u64, u64, u64, u32, u32, u32, u64, i64, i64, i64, i64);
fn stamp(m: &Metadata) -> Stamp {
    Stamp(
        m.dev(),
        m.ino(),
        m.len(),
        m.uid(),
        m.gid(),
        m.mode(),
        m.nlink(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    )
}
struct Held {
    file: File,
    path: PathBuf,
    stamp: Stamp,
}
impl Held {
    fn new(file: File, path: PathBuf, directory: bool, max: usize) -> Result<Self> {
        let metadata = file.metadata()?;
        ensure!(
            metadata.uid() == rustix::process::geteuid().as_raw(),
            "fixture owner"
        );
        ensure!(
            metadata.mode() & 0o7777 == if directory { 0o700 } else { 0o600 },
            "fixture mode"
        );
        ensure!(
            if directory {
                metadata.is_dir()
            } else {
                metadata.is_file() && metadata.nlink() == 1 && metadata.len() <= max as u64
            },
            "fixture object"
        );
        let held = Self {
            file,
            path,
            stamp: stamp(&metadata),
        };
        held.verify()?;
        Ok(held)
    }
    fn verify(&self) -> Result<()> {
        ensure!(
            stamp(&self.file.metadata()?) == self.stamp,
            "held fixture changed"
        );
        ensure!(
            stamp(&fs::symlink_metadata(&self.path)?) == self.stamp,
            "named fixture changed"
        );
        Ok(())
    }
    fn bytes(&self, limit: usize) -> Result<Vec<u8>> {
        self.verify()?;
        let mut output = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            let count = self.file.read_at(&mut buffer, output.len() as u64)?;
            if count == 0 {
                break;
            }
            ensure!(
                output.len().checked_add(count).is_some_and(|n| n <= limit),
                "fixture byte limit"
            );
            output.extend_from_slice(&buffer[..count]);
        }
        self.verify()?;
        Ok(output)
    }
}
fn inventory(path: &Path, expected: &[&str]) -> Result<()> {
    let mut names = Vec::new();
    for entry in fs::read_dir(path)? {
        ensure!(names.len() < expected.len(), "unexpected fixture member");
        names.push(entry?.file_name());
    }
    names.sort();
    let mut expected = expected
        .iter()
        .map(std::ffi::OsString::from)
        .collect::<Vec<_>>();
    expected.sort();
    ensure!(names == expected, "fixture inventory");
    Ok(())
}
pub struct Fixture {
    root: Held,
    state: Held,
    marker: Held,
    registry: Held,
    bytes: Vec<u8>,
}
impl Fixture {
    pub fn capture(path: &Path) -> Result<Self> {
        ensure!(
            path.is_absolute()
                && path.components().all(|p| matches!(
                    p,
                    std::path::Component::RootDir | std::path::Component::Normal(_)
                )),
            "fixture absolute path"
        );
        ensure!(path.canonicalize()? == path, "fixture physical path");
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let root = Held::new(
            File::from(open(path, flags | OFlags::DIRECTORY, Mode::empty())?),
            path.into(),
            true,
            0,
        )?;
        let state_path = path.join(".service-lasso");
        let state = Held::new(
            File::from(openat(
                &root.file,
                ".service-lasso",
                flags | OFlags::DIRECTORY,
                Mode::empty(),
            )?),
            state_path.clone(),
            true,
            0,
        )?;
        let marker = Held::new(
            File::from(openat(
                &root.file,
                ".generated-instance-registry",
                flags,
                Mode::empty(),
            )?),
            path.join(".generated-instance-registry"),
            false,
            MARKER.len(),
        )?;
        ensure!(marker.bytes(MARKER.len())? == MARKER, "fixture marker");
        let registry = Held::new(
            File::from(openat(&state.file, "instances.json", flags, Mode::empty())?),
            state_path.join("instances.json"),
            false,
            LIMIT,
        )?;
        let bytes = registry.bytes(LIMIT)?;
        let source = Self {
            root,
            state,
            marker,
            registry,
            bytes,
        };
        source.verify()?;
        Ok(source)
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn verify(&self) -> Result<()> {
        self.root.verify()?;
        self.state.verify()?;
        self.marker.verify()?;
        self.registry.verify()?;
        inventory(
            &self.root.path,
            &[".generated-instance-registry", ".service-lasso"],
        )?;
        inventory(&self.state.path, &["instances.json"])?;
        ensure!(
            self.marker.bytes(MARKER.len())? == MARKER,
            "fixture marker changed"
        );
        ensure!(
            self.registry.bytes(LIMIT)? == self.bytes,
            "fixture bytes changed"
        );
        self.root.verify()?;
        self.state.verify()?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    fn source() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let state = root.path().join(".service-lasso");
        fs::create_dir(&state).unwrap();
        fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).unwrap();
        for (path, bytes) in [
            (root.path().join(".generated-instance-registry"), MARKER),
            (state.join("instances.json"), b"{\"instances\":[]}" as &[u8]),
        ] {
            fs::write(&path, bytes).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        root
    }
    #[test]
    fn held_source_refuses_same_identity_bytes_mode_substitution_and_late_member() {
        for mode in 0..4 {
            let root = source();
            let held = Fixture::capture(root.path()).unwrap();
            let path = root.path().join(".service-lasso/instances.json");
            match mode {
                0 => fs::write(&path, b"{\"instances\":[0]}").unwrap(),
                1 => fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap(),
                2 => {
                    let bytes = fs::read(&path).unwrap();
                    fs::rename(&path, path.with_extension("old")).unwrap();
                    fs::write(&path, bytes).unwrap();
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
                }
                _ => fs::write(root.path().join("foreign"), b"preserve").unwrap(),
            }
            assert!(held.verify().is_err());
            assert!(path.exists());
        }
    }
    #[test]
    fn fixed_marker_and_inventory_are_mandatory() {
        let root = source();
        let held = Fixture::capture(root.path()).unwrap();
        assert_eq!(held.bytes(), b"{\"instances\":[]}");
        held.verify().unwrap();
        fs::write(root.path().join(".generated-instance-registry"), b"wrong").unwrap();
        assert!(Fixture::capture(root.path()).is_err());
    }
}
