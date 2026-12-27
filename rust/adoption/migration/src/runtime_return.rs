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
    let life = &snapshot.documents["lifecycle-v1"];
    let lock = root.join("catalog/service-lasso.lock.json");
    let lock_bytes = || -> Result<Option<Vec<u8>>> {
        match fs::symlink_metadata(&lock) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
            Ok(_) => Ok(Some(read(&lock)?)),
        }
    };
    let admitted_lock = lock_bytes()?;
    let verify_sources = || -> Result<Value> {
        ensure!(target.snapshot()? == snapshot, "history changed");
        let history = lasso_native::runtime::verified_stopped_actions(target, &snapshot, ID)?;
        let result = if history.len() <= 128 {
            lasso_native::runtime::verify_complete_history(target, &snapshot)?;
            let original = actions(life, expected)?;
            ensure!(
                original["actionHistory"] == json!(history),
                "action sequence mismatch"
            );
            original
        } else {
            json!({"schemaVersion":"service-lasso.runtime-state.v1","running":false,
                "pid":null,"generationId":null,"lastAction":"stop","actionHistory":history})
        };
        let catalog = Inventory::load(&root.join("catalog"))?;
        ensure!(
            catalog.services.len() == 1
                && catalog.services.contains_key(ID)
                && life["root"] == json!(catalog.root)
                && life["digest"] == catalog.digest
                && lock_bytes()? == admitted_lock,
            "foreign catalog"
        );
        catalog.verify_lock()?;
        Ok(result)
    };
    let projection = verify_sources()?;
    let bytes = serde_json::to_vec(&projection)?;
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
    let mut held = held_stage(&stage, true)?;
    verify_member(&stage, &mut held, &bytes)?;
    held.sync_all()?;
    #[cfg(target_os = "linux")]
    let directory = {
        use std::os::unix::fs::OpenOptionsExt;
        let dir = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&state)?;
        dir.sync_all()?;
        dir
    };
    phase(pause, "HistoryStaged");
    if pause == Some("HistoryCheck") {
        println!("PAUSED HistoryCheck");
        std::io::stdout().flush()?;
        let mut resume = [0u8; 1];
        std::io::stdin().read_exact(&mut resume)?;
        ensure!(resume == [1], "invalid rehearsal signal");
    }
    ensure!(
        verify_sources()? == projection,
        "history projection changed"
    );
    safe(&previous, true)?;
    safe(&state, true)?;
    verify_member(&stage, &mut held, &bytes)?;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let named = fs::symlink_metadata(&state)?;
        let bound = directory.metadata()?;
        ensure!(
            (named.dev(), named.ino()) == (bound.dev(), bound.ino()),
            "replaced state directory"
        );
        publish_history(&directory)?;
        directory.sync_all()?;
    }
    #[cfg(not(target_os = "linux"))]
    publish_history(&stage, &output)?;
    ensure!(
        verify_sources()? == projection,
        "history projection changed"
    );
    verify_member(&output, &mut held, &bytes)?;
    Ok(())
}

fn held_stage(path: &Path, writable: bool) -> Result<fs::File> {
    safe(path, false)?;
    let mut options = OpenOptions::new();
    options.read(true).write(writable);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    Ok(options.open(path)?)
}

#[cfg(unix)]
fn identity(file: &fs::File) -> Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata()?;
    ensure!(
        m.is_file()
            && m.uid() == unsafe { libc::geteuid() }
            && m.nlink() == 1
            && m.mode() & 0o7777 == 0o600,
        "unsafe history member"
    );
    Ok((m.dev(), m.ino()))
}

#[cfg(windows)]
fn identity(file: &fs::File) -> Result<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The borrowed file and output pointer remain valid for this call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    ensure!(
        info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) == 0
            && info.nNumberOfLinks == 1,
        "unsafe history member"
    );
    Ok((
        info.dwVolumeSerialNumber.into(),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}

fn verify_member(path: &Path, file: &mut fs::File, bytes: &[u8]) -> Result<()> {
    use std::io::Seek;
    ensure!(
        identity(file)? == identity(&held_stage(path, false)?)?,
        "replaced history member"
    );
    file.rewind()?;
    let mut actual = Vec::new();
    file.take(bytes.len() as u64 + 1).read_to_end(&mut actual)?;
    ensure!(actual == bytes, "changed runtime stage");
    Ok(())
}

#[cfg(target_os = "linux")]
fn publish_history(directory: &fs::File) -> Result<()> {
    use std::os::fd::AsRawFd;
    let from = c"runtime.history-pending";
    let to = c"runtime.json";
    // Both paths are live and NUL terminated in the same private directory.
    if unsafe {
        libc::renameat2(
            directory.as_raw_fd(),
            from.as_ptr(),
            directory.as_raw_fd(),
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
    fn identical_replacement_is_not_the_synced_member() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("lasso-history-held-{}", std::process::id()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&dir)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&dir)?;
        let path = dir.join("history");
        let original = dir.join("original");
        let write = || -> Result<()> {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            options.open(&path)?.write_all(b"history")?;
            Ok(())
        };
        write()?;
        let mut file = held_stage(&path, true)?;
        verify_member(&path, &mut file, b"history")?;
        file.sync_all()?;
        fs::rename(&path, &original)?;
        write()?;
        assert!(verify_member(&path, &mut file, b"history").is_err());
        verify_member(&original, &mut file, b"history")?;
        drop(file);
        fs::remove_file(path)?;
        fs::remove_file(original)?;
        fs::remove_dir(dir)?;
        Ok(())
    }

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
