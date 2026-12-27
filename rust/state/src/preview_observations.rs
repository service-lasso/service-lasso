//! Private generated-source prototype only; compiled under Linux tests.
//! No production constructor, actor admission, public protocol or raw output.
use crate::{Error, Result, RuntimeLogs, decode_bounded_json, io};
use cap_std::fs::{Dir, File};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

const MANIFEST_LIMIT: usize = 1024 * 1024;
const RUNTIME_LIMIT: usize = 128 * 1024;
const PASS_BUDGET: usize = 8 * 1024 * 1024;
const STREAMS: [&str; 3] = ["service.log", "stdout.log", "stderr.log"];

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp(u64, u64, u64, u32, u32, u32, u64, i64, i64, i64, i64);
fn stamp(file: &std::fs::File) -> Result<Stamp> {
    let m = file.metadata()?;
    Ok(Stamp(
        m.dev(),
        m.ino(),
        m.nlink(),
        m.uid(),
        m.gid(),
        m.mode(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    ))
}
fn file_stamp(file: &File) -> Result<Stamp> {
    stamp(&file.try_clone()?.into_std())
}
fn dir_stamp(dir: &Dir) -> Result<Stamp> {
    stamp(&dir.try_clone()?.into_std_file())
}

struct Held {
    file: File,
    stamp: Stamp,
    hash: [u8; 32],
}
impl Held {
    fn capture(dir: &Dir, name: &str, limit: usize, budget: &mut usize) -> Result<(Self, Vec<u8>)> {
        let mut file = io::open(dir, name, false)?;
        let before = file_stamp(&file)?;
        let size = file
            .metadata()?
            .len()
            .try_into()
            .map_err(|_| Error::Oversized)?;
        if size > limit {
            return Err(Error::Oversized);
        }
        *budget = budget.checked_sub(size).ok_or(Error::Oversized)?;
        let mut bytes = Vec::new();
        (&mut file).take(size as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() != size || file_stamp(&file)? != before {
            return Err(Error::Corrupt);
        }
        let hash = Sha256::digest(&bytes).into();
        Ok((
            Self {
                file,
                stamp: before,
                hash,
            },
            bytes,
        ))
    }
    fn verify(&self, dir: &Dir, name: &str, limit: usize, budget: &mut usize) -> Result<()> {
        if file_stamp(&self.file)? != self.stamp {
            return Err(Error::Corrupt);
        }
        let (current, _) = Self::capture(dir, name, limit, budget)?;
        if current.stamp != self.stamp || current.hash != self.hash {
            return Err(Error::Corrupt);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fields {
    broker_present: bool,
    command_redacted: bool,
    totals: [u64; 3],
}

// This type deliberately has no Debug/Serialize/Clone or production export.
struct Captured {
    path: PathBuf,
    id: String,
    dirs: [Dir; 5],
    stamps: [Stamp; 5],
    manifest: Held,
    runtime: Held,
    streams: [(File, Stamp); 3],
    logs: RuntimeLogs,
    log_bytes: usize,
    broker_present: bool,
    command_redacted: bool,
}

fn settled(dir: &Dir) -> Result<()> {
    for (count, entry) in dir.entries()?.enumerate() {
        if count >= 256 {
            return Err(Error::Oversized);
        }
        let name = entry?.file_name();
        use std::os::unix::ffi::OsStrExt;
        let bytes = name.as_bytes();
        if bytes.starts_with(b"runtime.json") && bytes != b"runtime.json" {
            return Err(Error::Corrupt);
        }
    }
    Ok(())
}

fn nonblank(text: &str) -> u64 {
    text.split('\n')
        .filter(|line| {
            !line
                .trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}')
                .is_empty()
        })
        .count() as u64
}

impl Captured {
    fn capture(path: &Path, id: &str, expected: &Value) -> Result<Self> {
        if id.len() > 128
            || !io::safe_name(id.strip_prefix('@').unwrap_or(id))
            || expected["id"].as_str() != Some(id)
        {
            return Err(Error::UnsafePath);
        }
        let root = io::root(path)?;
        let service = io::child(&root, id, false)?;
        let state = io::child(&service, ".state", false)?;
        let logs_dir = io::child(&service, "logs", false)?;
        let runtime_logs = io::child(&logs_dir, "runtime", false)?;
        let dirs = [root, service, state, logs_dir, runtime_logs];
        let stamps = [
            dir_stamp(&dirs[0])?,
            dir_stamp(&dirs[1])?,
            dir_stamp(&dirs[2])?,
            dir_stamp(&dirs[3])?,
            dir_stamp(&dirs[4])?,
        ];
        settled(&dirs[2])?;
        let mut budget = PASS_BUDGET;
        let (manifest, bytes) =
            Held::capture(&dirs[1], "service.json", MANIFEST_LIMIT, &mut budget)?;
        let value = decode_bounded_json(&bytes)?;
        if value != *expected || !value.is_object() {
            return Err(Error::Corrupt);
        }
        // The complete original manifest proves field presence/absence; an
        // omitted API field or missing document cannot supply this fact.
        let broker_present = value.get("broker").is_some_and(|v| !v.is_null());
        let (runtime, bytes) = Held::capture(&dirs[2], "runtime.json", RUNTIME_LIMIT, &mut budget)?;
        let value = decode_bounded_json(&bytes)?;
        if value["schemaVersion"] != "service-lasso.runtime-state.v1" {
            return Err(Error::Corrupt);
        }
        let command_redacted = match value.get("command") {
            Some(Value::Null) => false,
            Some(Value::String(command)) => !command.is_empty(),
            _ => return Err(Error::Corrupt),
        };
        let mut held = Vec::new();
        for name in STREAMS {
            let file = io::open(&dirs[4], name, false)?;
            let before = file_stamp(&file)?;
            held.push((file, before));
        }
        let before = budget;
        let logs = RuntimeLogs::capture_bounded(path, id, expected, &mut budget)?;
        let log_bytes = before - budget;
        let source = Self {
            path: path.into(),
            id: id.into(),
            dirs,
            stamps,
            manifest,
            runtime,
            streams: held.try_into().map_err(|_| Error::Corrupt)?,
            logs,
            log_bytes,
            broker_present,
            command_redacted,
        };
        source.fields()?;
        Ok(source)
    }

    fn fields(&self) -> Result<Fields> {
        let current = io::root(&self.path)?;
        if dir_stamp(&current)? != self.stamps[0] {
            return Err(Error::Corrupt);
        }
        let service = io::child(&current, &self.id, false)?;
        let state = io::child(&service, ".state", false)?;
        let logs = io::child(&service, "logs", false)?;
        let runtime = io::child(&logs, "runtime", false)?;
        let named = [current, service, state, logs, runtime];
        for (i, dir) in named.iter().enumerate() {
            if dir_stamp(dir)? != self.stamps[i] || dir_stamp(&self.dirs[i])? != self.stamps[i] {
                return Err(Error::Corrupt);
            }
        }
        settled(&named[2])?;
        let mut budget = PASS_BUDGET;
        self.manifest
            .verify(&named[1], "service.json", MANIFEST_LIMIT, &mut budget)?;
        self.runtime
            .verify(&named[2], "runtime.json", RUNTIME_LIMIT, &mut budget)?;
        for (name, (held, before)) in STREAMS.into_iter().zip(&self.streams) {
            let file = io::open(&named[4], name, false)?;
            if file_stamp(held)? != *before || file_stamp(&file)? != *before {
                return Err(Error::Corrupt);
            }
        }
        // RuntimeLogs bounds its own recheck by the exact captured read total.
        // Charge that complete upper bound before invoking it, too.
        let _remaining = budget.checked_sub(self.log_bytes).ok_or(Error::Oversized)?;
        let observed = self.logs.verified()?;
        let mut totals = [0; 3];
        for (slot, text) in totals.iter_mut().zip(observed) {
            *slot = nonblank(text.ok_or(Error::Corrupt)?);
        }
        Ok(Fields {
            broker_present: self.broker_present,
            command_redacted: self.command_redacted,
            totals,
        })
    }
}

#[test]
fn generated_source_requires_explicit_runtime_and_complete_files() -> Result<()> {
    use std::{fs, os::unix::fs::PermissionsExt};
    let root = tempfile::tempdir()?.keep();
    eprintln!(
        "Generated observation fixture retained on failure: {}",
        root.display()
    );
    fs::write(
        root.join("generated-preview-observations.fixture"),
        b"generated-only-v1\n",
    )?;
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
    let catalog = root.join("catalog");
    let service = catalog.join("demo");
    fs::create_dir_all(service.join(".state"))?;
    fs::create_dir_all(service.join("logs/runtime"))?;
    let expected = serde_json::json!({"id":"demo","name":"Generated","description":"Generated fixture","executable":"unused"});
    fs::write(
        service.join("service.json"),
        serde_json::to_vec(&expected).map_err(|_| Error::Corrupt)?,
    )?;
    fs::write(
        service.join(".state/runtime.json"),
        br#"{"schemaVersion":"service-lasso.runtime-state.v1","command":null}"#,
    )?;
    for name in STREAMS {
        fs::write(
            service.join("logs/runtime").join(name),
            " \r\n\u{feff}\n".as_bytes(),
        )?;
    }
    for path in [
        &catalog,
        &service,
        &service.join(".state"),
        &service.join("logs"),
        &service.join("logs/runtime"),
    ] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    for path in [
        service.join("service.json"),
        service.join(".state/runtime.json"),
        service.join("logs/runtime/service.log"),
        service.join("logs/runtime/stdout.log"),
        service.join("logs/runtime/stderr.log"),
    ] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    let source = Captured::capture(&catalog, "demo", &expected)?;
    assert!(!source.fields()?.command_redacted);
    assert!(!source.fields()?.broker_present);
    assert_eq!(source.fields()?.totals, [0; 3]);
    fs::write(service.join(".state/runtime.json.pending"), b"pending")?;
    assert!(source.fields().is_err());
    assert!(Captured::capture(&catalog, "demo", &expected).is_err());
    fs::remove_file(service.join(".state/runtime.json.pending"))?;
    // Directory metadata changes invalidate the captured observation even
    // after a pending name disappears; a fresh capture is required.
    assert!(source.fields().is_err());
    drop(source);
    let source = Captured::capture(&catalog, "demo", &expected)?;
    fs::write(
        service.join("logs/runtime/stdout.log"),
        b"private fixture line\n",
    )?;
    assert!(source.fields().is_err());
    drop(source);
    let source = Captured::capture(&catalog, "demo", &expected)?;
    assert_eq!(source.fields()?.totals, [0, 1, 0]);
    fs::set_permissions(
        service.join("service.json"),
        fs::Permissions::from_mode(0o640),
    )?;
    assert!(source.fields().is_err());
    drop(source);
    fs::set_permissions(
        service.join("service.json"),
        fs::Permissions::from_mode(0o600),
    )?;
    fs::remove_file(service.join(".state/runtime.json"))?;
    assert!(Captured::capture(&catalog, "demo", &expected).is_err());
    fs::write(
        service.join(".state/runtime.json"),
        br#"{"schemaVersion":"service-lasso.runtime-state.v1"}"#,
    )?;
    assert!(Captured::capture(&catalog, "demo", &expected).is_err());
    fs::write(
        service.join(".state/runtime.json"),
        br#"{"schemaVersion":"service-lasso.runtime-state.v1","command":" "}"#,
    )?;
    let source = Captured::capture(&catalog, "demo", &expected)?;
    assert!(source.fields()?.command_redacted);
    drop(source);
    fs::remove_file(service.join("logs/runtime/stderr.log"))?;
    assert!(Captured::capture(&catalog, "demo", &expected).is_err());
    fs::remove_dir_all(root)?;
    Ok(())
}
