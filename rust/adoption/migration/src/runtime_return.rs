//! A closed, stopped action projection for the disposable previous reader.
//! Never grants restoration of the original workspace or runtime authority.
use super::*;
use lasso_native::manifest::Inventory;

const ID: &str = "migration-demo";

fn actions(life: &Value, generation: u64) -> Result<Value> {
    ensure!(
        life["phase"] == "stopped"
            && life.get("pending").is_some_and(Value::is_null)
            && life["desired"] == json!([])
            && life["owners"] == json!({}),
        "unsettled service history"
    );
    let audit = life["audit"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("no action history"))?;
    ensure!(
        (2..=128).contains(&audit.len()),
        "incomplete action history"
    );
    let mut prior = 0;
    let mut live = false;
    let mut launches = 0u64;
    let mut history = Vec::with_capacity(audit.len());
    for entry in audit {
        let revision = entry["revision"].as_u64().unwrap_or(0);
        ensure!(
            entry["serviceId"] == ID
                && entry["ok"] == true
                && revision > prior
                && revision < generation,
            "invalid action history"
        );
        let action = entry["action"].as_str().unwrap_or_default();
        match (live, action) {
            (false, "start") | (true, "restart") => {
                live = true;
                launches += 1;
            }
            (true, "stop") => live = false,
            _ => bail!("invalid lifecycle transition"),
        }
        history.push(action);
        prior = revision;
    }
    ensure!(
        !live && life["launches"] == json!({"migration-demo":launches}),
        "unsettled launch count"
    );
    Ok(
        json!({"schemaVersion":"service-lasso.runtime-state.v1","running":false,
        "pid":null,"generationId":null,"lastAction":"stop","actionHistory":history}),
    )
}

pub(super) fn export(
    root: &Path,
    target: &Workspace,
    expected: u64,
    pause: Option<&str>,
) -> Result<()> {
    let snapshot = target.snapshot()?;
    ensure!(snapshot.generation == expected, "stale history generation");
    lasso_native::runtime::inspect_stopped_accounting(&snapshot)?;
    let catalog = Inventory::load(&root.join("catalog"))?;
    catalog.verify_lock()?;
    let life = &snapshot.documents["lifecycle-v1"];
    ensure!(
        catalog.services.len() == 1
            && catalog.services.contains_key(ID)
            && life["root"] == json!(catalog.root)
            && life["digest"] == catalog.digest,
        "foreign catalog"
    );
    lasso_native::runtime::verify_complete_history(target, &snapshot)?;
    let bytes = serde_json::to_vec(&actions(life, expected)?)?;
    let previous = root.join("previous-reader");
    safe(&previous, true)?;
    let state = previous.join(".state");
    safe(&state, true)?;
    let output = state.join("runtime.json");
    ensure!(
        matches!(fs::symlink_metadata(&output), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
        "occupied runtime output"
    );
    let stage = state.join("runtime.history-pending");
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(&stage) {
        Ok(mut file) => {
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    // A killed writer may have completed the bytes but missed the flush.
    ensure!(read(&stage)? == bytes, "changed runtime stage");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            fs::symlink_metadata(&stage)?.mode() & 0o7777 == 0o600,
            "nonprivate history stage"
        );
    }
    OpenOptions::new().write(true).open(&stage)?.sync_all()?;
    #[cfg(unix)]
    fs::File::open(&state)?.sync_all()?;
    phase(pause, "HistoryStaged");
    safe(&previous, true)?;
    safe(&state, true)?;
    ensure!(
        read(&stage)? == bytes && target.snapshot()? == snapshot,
        "history changed"
    );
    publish_history(&stage, &output)?;
    #[cfg(unix)]
    fs::File::open(&state)?.sync_all()?;
    ensure!(
        read(&output)? == bytes && target.snapshot()? == snapshot,
        "runtime export not confirmed"
    );
    Ok(())
}

#[cfg(target_os = "linux")]
fn publish_history(stage: &Path, output: &Path) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let from = std::ffi::CString::new(stage.as_os_str().as_bytes())?;
    let to = std::ffi::CString::new(output.as_os_str().as_bytes())?;
    // Both paths are live and NUL terminated in the same private directory.
    if unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(windows)]
fn publish_history(stage: &Path, output: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let from = wide(stage);
    let to = wide(output);
    // Both buffers are live and terminated. Deliberately omit REPLACE_EXISTING.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn publish_history(_: &Path, _: &Path) -> Result<()> {
    bail!("unsupported history publication host")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_or_unfinished_cycles_are_refused() {
        let valid = json!({"phase":"stopped","pending":null,"desired":[],"owners":{},
            "launches":{"migration-demo":1},"audit":[
            {"serviceId":ID,"action":"start","ok":true,"revision":2},
            {"serviceId":ID,"action":"stop","ok":true,"revision":4}]});
        let result = actions(&valid, 5).unwrap();
        assert_eq!(result["actionHistory"], json!(["start", "stop"]));
        assert!(actions(&valid, 4).is_err());
        for (pointer, bad) in [
            ("/phase", json!("running")),
            ("/owners", json!({"migration-demo":17})),
            ("/pending", json!(ID)),
            ("/desired", json!([ID])),
            ("/launches/migration-demo", json!(2)),
            ("/audit/0/serviceId", json!("other")),
            ("/audit/1/action", json!("restart")),
            ("/audit/1/action", json!("install")),
            ("/audit/0/action", json!("stop")),
            ("/audit/0/action", json!("restart")),
            ("/audit/1/action", json!("start")),
            ("/audit/0/revision", json!(4)),
            ("/audit/1/ok", json!(false)),
            ("/audit", json!([])),
        ] {
            let mut copy = valid.clone();
            *copy.pointer_mut(pointer).unwrap() = bad;
            assert!(actions(&copy, 5).is_err(), "{pointer}");
        }
    }
}
