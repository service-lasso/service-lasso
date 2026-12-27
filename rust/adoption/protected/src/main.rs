//! Generated-only protected preflight and private snapshot, never adoption authority.
mod claims;
#[cfg(target_os = "linux")]
mod snapshot;
mod prior_audit;
use anyhow::{Result, bail, ensure};
use lasso_state::Workspace;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
fn safe(path: &Path, directory: bool) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        !meta.file_type().is_symlink()
            && if directory {
                meta.is_dir()
            } else {
                meta.is_file()
            },
        "redirected protected member"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o022 == 0,
            "untrusted protected owner/mode"
        );
        ensure!(directory || meta.nlink() == 1, "linked protected member");
        if !directory {
            ensure!(
                meta.mode() & 0o077 == 0,
                "protected member readable by others"
            );
        }
    }
    Ok(())
}
fn read(root: &Path, relative: &str) -> Result<Vec<u8>> {
    read_member(root, relative, false)
}
fn read_member(root: &Path, relative: &str, sync: bool) -> Result<Vec<u8>> {
    ensure!(
        !relative.is_empty() && relative.len() <= 1024,
        "invalid inventory member"
    );
    let parts: Vec<_> = relative.split('/').collect();
    ensure!(
        parts.iter().all(|p| !p.is_empty()
            && *p != "."
            && *p != ".."
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))),
        "invalid inventory path"
    );
    let mut path = root.to_path_buf();
    let mut ancestors = vec![(root.to_owned(), fs::symlink_metadata(root)?)];
    for part in &parts[..parts.len() - 1] {
        path.push(part);
        safe(&path, true)?;
        ancestors.push((path.clone(), fs::symlink_metadata(&path)?));
    }
    path.push(parts.last().unwrap());
    safe(&path, false)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut file = options.open(&path)?;
    let held = file.metadata()?;
    ensure!(
        held.len() <= lasso_state::MAX_BYTES as u64,
        "protected member quota"
    );
    let mut bytes = Vec::new();
    std::io::Read::by_ref(&mut file)
        .take(lasso_state::MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= lasso_state::MAX_BYTES,
        "protected member quota"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if sync {
            use std::os::unix::fs::OpenOptionsExt;
            file.sync_all()?;
            for (ancestor, before) in ancestors.iter().rev() {
                let dir = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                    .open(ancestor)?;
                let meta = dir.metadata()?;
                ensure!(
                    meta.dev() == before.dev() && meta.ino() == before.ino(),
                    "changed directory before sync"
                );
                dir.sync_all()?;
            }
        }
        for (ancestor, before) in &ancestors {
            safe(ancestor, true)?;
            let after = fs::symlink_metadata(ancestor)?;
            ensure!(
                before.dev() == after.dev() && before.ino() == after.ino(),
                "protected ancestry replaced"
            );
        }
        let named = fs::symlink_metadata(&path)?;
        let after = file.metadata()?;
        ensure!(
            held.dev() == named.dev()
                && held.ino() == named.ino()
                && held.dev() == after.dev()
                && held.ino() == after.ino()
                && after.nlink() == 1
                && after.uid() == unsafe { libc::geteuid() }
                && after.mode() & 0o077 == 0,
            "protected member replaced"
        );
    }
    Ok(bytes)
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn private_payload(value: &Value) -> Result<&Value> {
    ensure!(
        value["version"] == 1
            && value["protection"] == "owner-only-file"
            && value["payload"].is_object(),
        "unsupported protected envelope"
    );
    Ok(&value["payload"])
}
fn allowed(name: &str) -> bool {
    let fixed = [
        "workspace/.service-lasso/secretsbroker/runtime-credentials.json",
        "workspace/.service-lasso/secretsbroker/store.json",
        "workspace/.service-lasso/secretsbroker/audit.jsonl",
        "workspace/.service-lasso/secretsbroker/audit-events.jsonl",
        "workspace/.service-lasso/local-operator-auth.json",
        "workspace/.service-lasso/mcp/operations.json",
        "workspace/.service-lasso/mcp/guarded-actions.json",
        "services/protected-demo/.state/recovery.json",
        "services/protected-demo/.state/action-runs.json",
        "services/protected-demo/data/effects",
    ];
    fixed.contains(&name)
        || name
            .strip_prefix("workspace/.service-lasso/mcp/idempotency/")
            .and_then(|s| s.strip_suffix(".json"))
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        || [
            "workspace/.service-lasso/audit/runtime/",
            "services/protected-demo/.state/audit/",
        ]
        .iter()
        .any(|prefix| {
            name.strip_prefix(prefix)
                .and_then(|s| s.strip_suffix(".jsonl"))
                .is_some_and(|s| {
                    s.len() == 10 && s.bytes().all(|b| b.is_ascii_digit() || b == b'-')
                })
        })
}
fn run() -> Result<()> {
    ensure!(cfg!(target_os = "linux"), "Linux focused preflight only");
    let args: Vec<_> = std::env::args().collect();
    ensure!(
        args.len() == 3,
        "explicit generated root and preflight|hold required"
    );
    let root = PathBuf::from(&args[1]);
    ensure!(
        root.is_absolute()
            && root
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with("lasso-protected-")),
        "generated protected root required"
    );
    safe(&root, true)?;
    ensure!(
        fs::canonicalize(&root)? == root,
        "redirected generated ancestry"
    );
    ensure!(
        read(&root, "REHEARSAL")? == b"protected-generated-only-v1\n",
        "generated marker required"
    );
    let _lease = Workspace::open(root.join("workspace"))?;
    if args[2] == "hold" {
        println!("HELD");
        std::io::stdout().flush()?;
        loop {
            std::thread::park();
        }
    }
    ensure!(
        matches!(
            args[2].as_str(),
            "preflight"
                | "lookup"
                | "snapshot"
                | "resume-snapshot"
                | "pause-snapshot"
                | "verify-return"
                | "pause-operator"
                | "restore-operator"
                | "resume-operator"
                | "pause-prefix"
                | "resume-prefix"
                | "pause-resumed"
        ),
        "unknown protected operation"
    );
    #[cfg(target_os = "linux")]
    let guard = (!matches!(args[2].as_str(), "preflight" | "lookup"))
        .then(|| snapshot::guard(&root))
        .transpose()?;
    let original = read(&root, "INVENTORY.json")?;
    let manifest = lasso_state::decode_bounded_json(&original)?;
    ensure!(
        manifest.as_object().is_some_and(|m| m.len() == 2),
        "invalid inventory"
    );
    ensure!(manifest["version"] == 1, "unsupported protected inventory");
    let entries = manifest["members"]
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("closed member inventory required"))?;
    ensure!(
        (8..=128).contains(&entries.len()),
        "protected inventory count"
    );
    let mandatory = [
        "workspace/.service-lasso/secretsbroker/runtime-credentials.json",
        "workspace/.service-lasso/secretsbroker/store.json",
        "workspace/.service-lasso/secretsbroker/audit.jsonl",
        "workspace/.service-lasso/secretsbroker/audit-events.jsonl",
        "workspace/.service-lasso/local-operator-auth.json",
        "workspace/.service-lasso/mcp/operations.json",
        "workspace/.service-lasso/mcp/guarded-actions.json",
        "services/protected-demo/.state/recovery.json",
        "services/protected-demo/.state/action-runs.json",
        "services/protected-demo/data/effects",
    ];
    let mut expected: std::collections::BTreeSet<String> =
        mandatory.iter().map(|s| (*s).to_owned()).collect();
    for prefix in [
        "workspace/.service-lasso/mcp/idempotency/",
        "workspace/.service-lasso/audit/runtime/",
        "services/protected-demo/.state/audit/",
    ] {
        safe(&root.join(prefix), true)?;
        let mut count = 0;
        for entry in fs::read_dir(root.join(prefix))? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("invalid protected inventory name"))?;
            if name.ends_with(".lock") {
                continue;
            }
            let member = format!("{prefix}{name}");
            ensure!(
                allowed(&member) && entry.file_type()?.is_file(),
                "unexpected protected inventory member"
            );
            expected.insert(member);
            count += 1;
        }
        ensure!(count > 0, "required protected category absent");
    }
    ensure!(
        entries
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            == expected,
        "incomplete protected member inventory"
    );
    let mut claims = Vec::new();
    let mut receipt = None;
    let mut active = 0;
    let mut completed = 0;
    let mut idempotency = 0;
    let mut runtime = false;
    let mut auth = false;
    let mut store = false;
    let mut history = false;
    let mut audit = prior_audit::Sources::default();
    for (name, expected) in entries {
        ensure!(allowed(name), "unadmitted protected member");
        let mut bytes = read(&root, name)?;
        ensure!(
            expected.as_str() == Some(hash(&bytes).as_str()),
            "protected member changed"
        );
        if name.ends_with("data/effects") {
            ensure!(bytes == b"x", "irreversible fixture effect replayed");
            continue;
        }
        if audit.collect(name, &mut bytes)? {
            continue;
        }
        if name.ends_with(".jsonl") {
            for line in bytes.split(|b| *b == b'\n').filter(|s| !s.is_empty()) {
                ensure!(
                    lasso_state::decode_bounded_json(line)?.is_object(),
                    "invalid protected audit row"
                );
            }
            continue;
        }
        let decoded = lasso_state::decode_bounded_json(&bytes);
        bytes.fill(0);
        let value = decoded?;
        if name.ends_with("runtime-credentials.json") {
            let p = private_payload(&value)?;
            ensure!(p["version"] == 1, "unsupported runtime identity");
            for key in ["apiToken", "launchSigningKey", "masterKey"] {
                ensure!(
                    p[key].as_str().is_some_and(|s| s.len() >= 32),
                    "invalid protected runtime credential"
                );
            }
            let workspace = root.join("workspace");
            let expected = format!(
                "slw_{}",
                &hash(workspace.to_str().unwrap().to_lowercase().as_bytes())[..24]
            );
            ensure!(
                p["workspaceId"] == expected
                    && p["storePath"].as_str()
                        == root
                            .join("workspace/.service-lasso/secretsbroker/store.json")
                            .to_str(),
                "foreign protected runtime identity"
            );
            runtime = true;
        } else if name.ends_with("secretsbroker/store.json") {
            ensure!(
                value["version"] == 1
                    && value["serviceId"] == "@secretsbroker"
                    && value["secrets"].is_object()
                    && value["rootIdentity"].is_object(),
                "unsupported Broker store"
            );
            store = true;
        } else if name.ends_with("local-operator-auth.json") {
            ensure!(
                value["version"] == 1 && value["credentialsAcknowledged"] == true,
                "unsupported local auth state"
            );
            for key in ["tokenSalt", "tokenHash", "passwordSalt", "passwordHash"] {
                ensure!(
                    value[key].as_str().is_some_and(|s| s.len() >= 16),
                    "invalid local auth hash"
                );
            }
            auth = true;
        } else if name.ends_with("mcp/operations.json") {
            let p = private_payload(&value)?;
            ensure!(p["version"] == 1, "unsupported operation ledger");
            for record in p["operations"]
                .as_array()
                .ok_or_else(|| anyhow::anyhow!("operation ledger required"))?
            {
                claims.push(record.clone());
                match record["status"].as_str() {
                    Some("running") => active += 1,
                    Some("succeeded") => completed += 1,
                    _ => bail!("uncovered operation status"),
                }
            }
        } else if name.contains("mcp/idempotency/") {
            let p = private_payload(&value)?;
            ensure!(
                p["status"] == "succeeded" && p["response"].is_object(),
                "unsupported irreversible receipt"
            );
            receipt = Some((name, p.clone()));
            idempotency += 1;
        } else if name.ends_with("mcp/guarded-actions.json") {
            let p = private_payload(&value)?;
            ensure!(
                p["version"] == 1 && p["confirmations"].is_array(),
                "unsupported confirmation ledger"
            );
        } else if name.ends_with("recovery.json") {
            ensure!(
                value["serviceId"] == "protected-demo"
                    && value["events"].as_array().is_some_and(|v| !v.is_empty()),
                "invalid recovery history"
            );
            history = true;
        } else if name.ends_with("action-runs.json") {
            ensure!(
                value.as_array().is_some_and(|rows| rows.len() == 1
                    && rows[0]["serviceId"] == "protected-demo"
                    && rows[0]["exitCode"] == 0),
                "invalid action history"
            );
        }
    }
    audit.verify()?;
    ensure!(
        runtime && auth && store && history && active == 1 && completed == 1 && idempotency == 1,
        "incomplete protected inventory"
    );
    let (name, value) = receipt.ok_or_else(|| anyhow::anyhow!("missing protected receipt"))?;
    claims::validate(&claims, name, &value)?;
    if args[2] == "lookup" {
        let mut bytes = Vec::new();
        std::io::stdin().take(8193).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 8192, "oversized lookup");
        let query = lasso_state::decode_bounded_json(&bytes)?;
        println!(
            "{}",
            json!({"state":claims::lookup(&claims,&query),"dispatch":false})
        );
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    if let Some(guard) = guard {
        return snapshot::capture(&root, &args[2], entries, &original, &guard);
    }
    println!(
        "{}",
        json!({"schemaVersion":"service-lasso.protected-preflight.v1","focused":true,"qualification":false,"memberCount":entries.len(),"activeClaims":active,"completedClaims":completed,"irreversibleReceipts":idempotency,"custody":"exclusive-native-lease","originals":"read-only-verified"})
    );
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        let reason = if error
            .downcast_ref::<lasso_state::Error>()
            .is_some_and(|e| matches!(e, lasso_state::Error::Busy))
        {
            "native lease held"
        } else {
            "unsupported or unsafe protected input"
        };
        eprintln!("protected preflight refused: {reason}; originals retained");
        std::process::exit(1);
    }
}
