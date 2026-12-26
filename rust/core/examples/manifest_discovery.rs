//! Generated Linux read-only comparison, never Runtime/Inventory admission.
#[cfg(target_os = "linux")]
#[path = "manifest_normalization/composed.rs"]
mod composed;
#[cfg(target_os = "linux")]
mod qualification {
    use anyhow::{Result, ensure};
    use lasso_native::manifest_normalization as m;
    use serde_json::{Value, json};
    use std::{
        collections::BTreeSet,
        ffi::CString,
        fs::{self, File, Metadata},
        io::Read,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::{ffi::OsStrExt, fs::MetadataExt},
        },
        path::{Path, PathBuf},
    };
    const MAX: usize = 4 * 1024 * 1024;
    #[derive(PartialEq, Eq)]
    struct Stamp(u64, u64, u64, u32, u64, i64, i64, i64, i64);
    fn stamp(m: &Metadata) -> Stamp {
        Stamp(
            m.dev(),
            m.ino(),
            m.nlink(),
            m.mode(),
            m.size(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
        )
    }
    fn open(parent: Option<&File>, name: &Path, directory: bool) -> Result<File> {
        let name = CString::new(name.as_os_str().as_bytes())?;
        let flags = libc::O_RDONLY
            | libc::O_CLOEXEC
            | libc::O_NOFOLLOW
            | libc::O_NONBLOCK
            | if directory { libc::O_DIRECTORY } else { 0 };
        // Child names are relative to a retained directory, never a substituted parent.
        let fd = unsafe {
            libc::openat(
                parent.map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd),
                name.as_ptr(),
                flags,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // openat returned this uniquely owned descriptor.
        let file = unsafe { File::from_raw_fd(fd) };
        let meta = file.metadata()?;
        ensure!(
            if directory {
                meta.is_dir()
            } else {
                meta.is_file() && meta.nlink() == 1
            },
            "unexpected held member"
        );
        Ok(file)
    }
    fn read(file: &File, limit: usize) -> Result<(Vec<u8>, Stamp)> {
        let before = stamp(&file.metadata()?);
        ensure!(
            file.metadata()?.size() <= limit as u64,
            "manifest size limit"
        );
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= limit && stamp(&file.metadata()?) == before,
            "changed or oversized member"
        );
        Ok((bytes, before))
    }
    fn same(
        parent: Option<&File>,
        name: &Path,
        original: &File,
        before: &Stamp,
        directory: bool,
    ) -> Result<()> {
        ensure!(
            stamp(&original.metadata()?) == *before
                && stamp(&open(parent, name, directory)?.metadata()?) == *before,
            "held or named member changed"
        );
        Ok(())
    }
    fn provenance(manifest: &Value, name: &str) -> Value {
        let artifact = &manifest["artifact"];
        let source = &artifact["source"];
        let platforms = artifact["platforms"]
            .as_object()
            .into_iter()
            .flat_map(|v| v.values())
            .collect::<Vec<_>>();
        let mut assets = platforms
            .iter()
            .filter_map(|p| p["assetName"].as_str())
            .collect::<Vec<_>>();
        assets.sort_by(|a, b| lasso_engine_prototype::locale(a, b));
        assets.dedup();
        json!({"sourcePath":format!("{name}/service.json"),"sourceType":source["type"],"repo":source["repo"],"releaseTag":source["tag"],"assetNames":assets,"checksumPresent":platforms.iter().any(|p|p.get("sha256").is_some_and(|v|v.as_str().is_some_and(|s|!s.is_empty()))||p.get("checksum").is_some_and(|v|!v.is_null())),"packagedRuntimeVersion":manifest["version"]})
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn held_readback_rejects_replacement_bytes_and_mode_drift() {
            use std::os::unix::fs::PermissionsExt;
            for drift in ["replace", "bytes", "mode", "directory"] {
                let temporary = tempfile::tempdir().unwrap();
                let path = temporary.path().join("service");
                fs::create_dir(&path).unwrap();
                fs::write(path.join("service.json"), b"first").unwrap();
                let directory = open(None, &path, true).unwrap();
                let directory_stamp = stamp(&directory.metadata().unwrap());
                let file = open(Some(&directory), Path::new("service.json"), false).unwrap();
                let (_, file_stamp) = read(&file, 16).unwrap();
                match drift {
                    "replace" => {
                        fs::rename(path.join("service.json"), path.join("held")).unwrap();
                        fs::write(path.join("service.json"), b"first").unwrap();
                    }
                    "bytes" => fs::write(path.join("service.json"), b"changed").unwrap(),
                    "mode" => fs::set_permissions(
                        path.join("service.json"),
                        fs::Permissions::from_mode(0o400),
                    )
                    .unwrap(),
                    "directory" => {
                        fs::rename(&path, temporary.path().join("original")).unwrap();
                        fs::create_dir(&path).unwrap();
                    }
                    _ => unreachable!(),
                }
                let refused = if drift == "directory" {
                    same(None, &path, &directory, &directory_stamp, true).is_err()
                } else {
                    same(
                        Some(&directory),
                        Path::new("service.json"),
                        &file,
                        &file_stamp,
                        false,
                    )
                    .is_err()
                };
                assert!(refused, "changed member must refuse");
            }
        }
    }
    pub fn run() -> Result<()> {
        let args = std::env::args_os().skip(1).collect::<Vec<_>>();
        ensure!(args.len() == 1, "one generated root required");
        let path = PathBuf::from(&args[0]);
        ensure!(
            path.is_absolute() && path.canonicalize()? == path,
            "canonical root required"
        );
        let root = open(None, &path, true)?;
        let root_stamp = stamp(&root.metadata()?);
        let marker = open(Some(&root), Path::new("DISCOVERY-QUALIFICATION"), false)?;
        let (bytes, marker_stamp) = read(&marker, 64)?;
        ensure!(
            bytes == b"generated-manifest-discovery-v1\n",
            "generated marker required"
        );
        let mut held = Vec::new();
        let mut names = BTreeSet::new();
        let mut rows = Vec::new();
        let mut total = 0usize;
        let mut output_bytes = 2usize;
        for (count, entry) in
            fs::read_dir(format!("/proc/self/fd/{}", root.as_raw_fd()))?.enumerate()
        {
            ensure!(count < 1024, "catalog entry limit");
            let entry = entry?;
            let kind = entry.file_type()?;
            ensure!(!kind.is_symlink(), "catalog alias refused");
            if !kind.is_dir() {
                continue;
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("UTF8 name required"))?;
            if name == ".service-lasso-removed" {
                continue;
            }
            ensure!(held.len() < 1000, "catalog service limit");
            lasso_native::manifest::part(&name)?;
            ensure!(
                names.insert(name.to_ascii_lowercase()),
                "case alias refused"
            );
            let directory = open(Some(&root), Path::new(&name), true)?;
            let directory_stamp = stamp(&directory.metadata()?);
            let file = open(Some(&directory), Path::new("service.json"), false)?;
            let (bytes, file_stamp) = read(&file, MAX - total)?;
            total += bytes.len();
            let value = m::decode_manifest(&bytes)?;
            let normalized = super::composed::projection(&value)?;
            let manifest = m::decode_manifest(normalized.as_bytes())?;
            ensure!(
                manifest["id"].as_str() == Some(&name),
                "directory ID mismatch"
            );
            let row = json!({"manifest":manifest,"manifestPath":format!("{name}/service.json"),"serviceRoot":name,"catalogProvenance":provenance(&manifest,&name)});
            let length = super::composed::render(&row)?.len() + usize::from(!rows.is_empty());
            ensure!(length <= MAX - output_bytes, "catalog output limit");
            output_bytes += length;
            rows.push(row);
            held.push((name, directory, directory_stamp, file, file_stamp));
        }
        rows.sort_by(|a, b| {
            lasso_engine_prototype::locale(
                a["manifest"]["id"].as_str().unwrap(),
                b["manifest"]["id"].as_str().unwrap(),
            )
        });
        for (name, directory, before, file, file_stamp) in &held {
            same(Some(&root), Path::new(name), directory, before, true)?;
            same(
                Some(directory),
                Path::new("service.json"),
                file,
                file_stamp,
                false,
            )?;
        }
        same(None, &path, &root, &root_stamp, true)?;
        same(
            Some(&root),
            Path::new("DISCOVERY-QUALIFICATION"),
            &marker,
            &marker_stamp,
            false,
        )?;
        let output = super::composed::render(&Value::Array(rows))?;
        ensure!(output.len() <= MAX, "output limit");
        println!("{output}");
        Ok(())
    }
}
#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    qualification::run()
}
#[cfg(not(target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("Linux qualification only")
}
