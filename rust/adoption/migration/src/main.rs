//! Closed-format development rehearsal, never a live-workspace migrator.
#[cfg(target_os = "linux")]
mod echo;
#[cfg(target_os = "linux")]
mod echo_snapshot;
#[cfg(target_os = "linux")]
mod observe;

#[cfg(target_os = "linux")]
mod localcert;

#[cfg(target_os = "linux")]
mod config_return;
mod runtime_return;
mod startup;
use anyhow::{Result, bail, ensure};
use lasso_state::{Change, Classification, WORKSPACE_POLICIES, Workspace};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

fn safe(path: &Path, directory: bool) -> Result<()> {
    let m = fs::symlink_metadata(path)?;
    ensure!(
        !m.file_type().is_symlink() && m.is_dir() == directory && (directory || m.is_file()),
        "redirected member"
    );
    #[cfg(windows)]
    {
        use std::os::windows::{fs::MetadataExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, GetFileInformationByHandle,
        };
        ensure!(
            m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "redirected member"
        );
        if !directory {
            let file = fs::File::open(path)?;
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            // The handle and output buffer are live for the duration of this call.
            if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            ensure!(info.nNumberOfLinks == 1, "linked member");
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o022 == 0,
            "untrusted owner/mode"
        );
        ensure!(directory || m.nlink() == 1, "linked member");
    }
    Ok(())
}
fn read(path: &Path) -> Result<Vec<u8>> {
    safe(path, false)?;
    let mut f = OpenOptions::new().read(true).open(path)?;
    ensure!(f.metadata()?.len() <= 262144, "oversized member");
    let mut out = Vec::new();
    std::io::Read::by_ref(&mut f)
        .take(262145)
        .read_to_end(&mut out)?;
    ensure!(out.len() <= 262144, "oversized member");
    Ok(out)
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn meta(bytes: &[u8]) -> Result<Value> {
    let v = lasso_state::decode_bounded_json(bytes)?;
    let o = v
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("metadata object required"))?;
    ensure!(
        o.len() == 2 && o.contains_key("dependencyGraphPosition") && v["favorite"].is_boolean(),
        "unsupported metadata schema"
    );
    let p = &v["dependencyGraphPosition"];
    if !p.is_null() {
        ensure!(
            p.as_object().is_some_and(|o| o.len() == 2),
            "unsupported position schema"
        );
        for k in ["x", "y"] {
            ensure!(
                p[k].as_i64()
                    .is_some_and(|n| (-100000..=100000).contains(&n)),
                "invalid position"
            );
        }
    }
    Ok(v)
}
fn phase(wanted: Option<&str>, actual: &str) {
    if wanted == Some(actual) {
        println!("PAUSED {actual}");
        std::io::stdout().flush().unwrap();
        loop {
            std::thread::park();
        }
    }
}
fn publish(path: &Path, bytes: &[u8], pause: Option<&str>) -> Result<()> {
    let pending = path.with_extension("migration-pending");
    // A prior interrupted publish is replayed only if its exact bytes match.
    if pending.exists() {
        ensure!(read(&pending)? == bytes, "divergent pending restore");
    } else {
        let mut o = OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&pending)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    phase(pause, "RestoreStaged");
    fs::rename(&pending, path)?;
    #[cfg(unix)]
    {
        std::fs::File::open(path.parent().unwrap())?.sync_all()?;
    }
    Ok(())
}
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    ensure!(
        args.len() >= 3,
        "usage: lasso-migration-rehearsal ABSOLUTE_GENERATED_ROOT import|write|restore|inspect [expected-generation] [pause-phase]"
    );
    let root = PathBuf::from(&args[1]);
    ensure!(
        root.is_absolute()
            && root
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("lasso-migration-")),
        "generated rehearsal root required"
    );
    safe(&root, true)?;
    #[cfg(windows)]
    let expected = {
        // Windows canonicalization adds the verbatim prefix to local drive paths.
        use std::path::{Component, Prefix};
        ensure!(
            matches!(root.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_))),
            "local generated root required"
        );
        PathBuf::from(format!(r"\\?\{}", root.display()))
    };
    #[cfg(unix)]
    let expected = root.clone();
    ensure!(
        fs::canonicalize(&root)? == expected,
        "redirected rehearsal ancestry"
    );
    ensure!(
        read(&root.join("REHEARSAL"))? == b"generated-only-v1\n",
        "rehearsal marker required"
    );
    #[cfg(target_os = "linux")]
    if matches!(args[2].as_str(), "localcert-import" | "localcert-return") {
        ensure!(args.len() == 3, "invalid store arguments");
        return localcert::transfer(&root, args[2] == "localcert-return");
    }
    #[cfg(target_os = "linux")]
    if matches!(args[2].as_str(), "observe-import" | "observe-return") {
        ensure!(args.len() == 3, "invalid store arguments");
        return observe::transfer(&root, args[2] == "observe-return");
    }
    #[cfg(target_os = "linux")]
    if matches!(args[2].as_str(), "echo-import" | "echo-return") {
        return echo::transfer(&root, args[2] == "echo-return", false);
    }
    #[cfg(target_os = "linux")]
    if matches!(args[2].as_str(), "echo-tui-import" | "echo-tui-return") {
        ensure!(args.len() == 3, "invalid terminal store arguments");
        return echo::transfer(&root, args[2] == "echo-tui-return", true);
    }
    #[cfg(target_os = "linux")]
    if matches!(
        args[2].as_str(),
        "archive-echo-legacy"
            | "archive-echo-native"
            | "archive-echo-tui-legacy"
            | "archive-echo-tui-native"
    ) {
        ensure!(args.len() == 3, "unexpected snapshot arguments");
        return echo_snapshot::archive(
            &root,
            args[2].ends_with("-native"),
            args[2].starts_with("archive-echo-tui-"),
        );
    }
    #[cfg(target_os = "linux")]
    if args[2] == "config-return" {
        return config_return::execute(&root, &args);
    }
    let legacy = root.join("legacy");
    let native = root.join("native");
    for path in [
        &legacy,
        &native,
        &root.join("service"),
        &root.join("service/.state"),
    ] {
        safe(path, true)?;
    }
    let path = root.join("service/.state/meta.json");
    let source = Workspace::open(&legacy)?;
    let mut target = Workspace::open(&native)?;
    let generation = target.generation()?;
    let pause = args.get(4).map(String::as_str);
    match args[2].as_str() {
        "startup-plan" | "startup-import" | "startup-disable" | "startup-export" => {
            startup::execute(&root, &mut target, &args)?;
            return Ok(());
        }
        "import" => {
            let mut envelopes = serde_json::Map::new();
            for policy in WORKSPACE_POLICIES {
                let inspection = source.inspect(&policy);
                ensure!(
                    matches!(
                        inspection.classification,
                        Classification::Current | Classification::Legacy
                    ),
                    "invalid {}: {:?}",
                    policy.schema_name,
                    inspection.classification
                );
                let bytes = read(&legacy.join(policy.relative_path))?;
                envelopes.insert(
                    policy.relative_path.into(),
                    json!({"sha256":hash(&bytes),"bytes":String::from_utf8(bytes)?}),
                );
            }
            let bytes = read(&path)?;
            let value = meta(&bytes)?;
            let archive = json!({"schemaVersion":"service-lasso.migration-rehearsal.v1","root":root,"legacy":legacy,"envelopes":envelopes,"metadataBytes":String::from_utf8(bytes.clone())?,"metadataSha256":hash(&bytes)});
            if let Some(prior) = target.read("migration-backup")? {
                ensure!(prior == archive, "source or backup changed");
            } else {
                ensure!(generation == 0, "nonempty native destination");
                target.commit_observed(
                    0,
                    vec![
                        Change::put("migration-backup", archive),
                        Change::put("service-meta", value),
                    ],
                    |p| phase(pause, &format!("{p:?}")),
                )?;
            }
        }
        "write" => {
            ensure!(
                target.read("migration-backup")?.is_some(),
                "import required"
            );
            let expected: u64 = args
                .get(3)
                .ok_or_else(|| anyhow::anyhow!("expected generation required"))?
                .parse()?;
            target.commit_observed(
                expected,
                vec![Change::put(
                    "service-meta",
                    json!({"favorite":true,"dependencyGraphPosition":{"x":87,"y":-19}}),
                )],
                |p| phase(pause, &format!("{p:?}")),
            )?;
        }
        "export-runtime" => {
            ensure!(
                args.len() == 4
                    || (args.len() == 5 && matches!(pause, Some("HistoryStaged" | "HistoryCheck"))),
                "expected generation required"
            );
            runtime_return::export(&root, &target, args[3].parse()?, pause)?;
        }
        "export-meta" => {
            let previous = root.join("previous-reader");
            safe(&previous, true)?;
            safe(&previous.join(".state"), true)?;
            let lifecycle = target
                .read("lifecycle-v1")?
                .ok_or_else(|| anyhow::anyhow!("no lifecycle"))?;
            ensure!(
                lifecycle["phase"] == "stopped"
                    && lifecycle["desired"] == json!([])
                    && lifecycle["owners"] == json!({}),
                "active owner"
            );
            let ledger = target
                .read("service-metadata-v1")?
                .ok_or_else(|| anyhow::anyhow!("missing metadata"))?;
            let value = &ledger["services"]["migration-demo"];
            let bytes = serde_json::to_vec(value)?;
            meta(&bytes)?;
            let output = previous.join(".state/meta.json");
            ensure!(
                matches!(fs::symlink_metadata(&output),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
                "existing output"
            );
            publish(&output, &bytes, None)?;
        }
        "restore" => {
            let snapshot = target.snapshot()?;
            ensure!(
                snapshot.documents.len() == 2,
                "unmapped accepted native writes; retain newest state"
            );
            let backup = target
                .read("migration-backup")?
                .ok_or_else(|| anyhow::anyhow!("backup required"))?;
            ensure!(
                backup["root"] == root.to_str().unwrap()
                    && backup["legacy"] == legacy.to_str().unwrap(),
                "backup identity mismatch"
            );
            for policy in WORKSPACE_POLICIES {
                let entry = &backup["envelopes"][policy.relative_path];
                let bytes = read(&legacy.join(policy.relative_path))?;
                ensure!(
                    entry["sha256"] == hash(&bytes) && entry["bytes"] == String::from_utf8(bytes)?,
                    "legacy envelope conflict"
                );
            }
            let original = backup["metadataBytes"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("invalid backup"))?
                .as_bytes();
            ensure!(backup["metadataSha256"] == hash(original), "corrupt backup");
            meta(original)?;
            let next = target
                .read("service-meta")?
                .ok_or_else(|| anyhow::anyhow!("metadata required"))?;
            let bytes = serde_json::to_vec_pretty(&next)?;
            meta(&bytes)?;
            let current = read(&path)?;
            ensure!(
                current == original || current == bytes,
                "legacy metadata conflict"
            );
            phase(pause, "BeforeRestore");
            publish(&path, &bytes, pause)?;
            phase(pause, "AfterRestore");
            ensure!(read(&path)? == bytes, "restore verification failed");
        }
        "inspect" => {}
        _ => bail!("unknown command"),
    }
    println!("{}", serde_json::to_string(&target.snapshot()?)?);
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}
