//! Archive old observations. Nothing here restores a process or supplies launch data.
use super::*;
use anyhow::Context;

fn checked_snapshot(path: &Path, native: bool) -> Result<Vec<u8>> {
    let bytes = read(path)?;
    let value = lasso_state::decode_bounded_json(&bytes)
        .map_err(|_| anyhow::anyhow!("invalid Echo snapshot"))?;
    let row = value.as_object().context("invalid Echo snapshot")?;
    let expected = [
        "service",
        "message",
        "startedAt",
        "lastAction",
        "logPath",
        "statePath",
        "databasePath",
        "httpHealthPort",
        "httpHealthUrl",
        "httpHealthMode",
        "tcpHealthPort",
        "tcpHealthAddress",
        "tcpHealthMode",
    ];
    let base = if native { "./runtime/" } else { "./" };
    ensure!(
        row.len() == expected.len() + 5
            && expected.iter().all(|k| value[*k].is_string())
            && value["service"] == "echo-service"
            && value["pid"]
                .as_u64()
                .is_some_and(|pid| (1..=u32::MAX as u64).contains(&pid))
            && value["actionCount"].as_u64().is_some()
            && value["statePath"] == format!("{base}state.json")
            && value["databasePath"] == format!("{base}echo.sqlite")
            && value["logPath"] == format!("{base}echo.log")
            && value["globalEnv"]
                .as_object()
                .is_some_and(|m| m.values().all(Value::is_string))
            && row
                .get("children")
                .is_some_and(|v| v.is_null() || v.as_array().is_some_and(Vec::is_empty))
            && value["recentEvents"].is_array(),
        "unsupported Echo snapshot"
    );
    Ok(bytes)
}

#[cfg(target_os = "linux")]
pub(super) fn archive(root: &Path, native_phase: bool) -> Result<()> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let native = root.join("native");
    let backup = root.join("backup");
    let legacy = root.join("legacy");
    for p in [&native, &backup, &legacy] {
        safe(p, true)?;
        ensure!(
            fs::metadata(p)?.mode() & 0o077 == 0,
            "private snapshot directory required"
        );
    }
    let ws = Workspace::open(&native)?;
    let state = ws.read("lifecycle-v1")?.context("no configured runtime")?;
    ensure!(
        state["phase"] == "stopped"
            && state["desired"] == json!([])
            && state["owners"] == json!({}),
        "active native service"
    );
    let initial = checked_snapshot(&legacy.join("state.json"), false)?;
    let old = backup.join("echo-observation-legacy.json");
    let (path, bytes) = if native_phase {
        ensure!(read(&old)? == initial, "retired Echo snapshot drift");
        let id = state["data_paths"]["echo-service"]
            .as_str()
            .context("missing Echo data binding")?;
        ensure!(
            id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid Echo binding"
        );
        let mut location = native;
        for part in [
            ".service-lasso",
            "native-state",
            "services",
            "run",
            "echo-service",
            id,
            "runtime",
        ] {
            location.push(part);
            safe(&location, true)?;
        }
        (
            backup.join("echo-observation-native.json"),
            checked_snapshot(&location.join("state.json"), true)?,
        )
    } else {
        (old, initial)
    };
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
    {
        Ok(mut file) => {
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    ensure!(
        read(&path)? == bytes && fs::metadata(&path)?.mode() & 0o077 == 0,
        "retired Echo snapshot drift"
    );
    fs::File::open(backup)?.sync_all()?;
    println!(
        "{}",
        json!({"archived":true,"owner":if native_phase{"native"}else{"legacy"}})
    );
    Ok(())
}
