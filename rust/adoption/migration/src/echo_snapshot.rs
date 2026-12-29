//! Archive old observations. Nothing here restores a process or supplies launch data.
use super::*;
use anyhow::Context;

pub(super) fn checked_snapshot(path: &Path, native: bool, terminal: bool) -> Result<Vec<u8>> {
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
    let base = if terminal && native {
        format!(
            "{}/",
            path.parent()
                .context("missing runtime")?
                .to_str()
                .context("invalid runtime path")?
        )
    } else if native {
        "./runtime/".to_owned()
    } else {
        "./".to_owned()
    };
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
pub(super) fn archive(root: &Path, native_phase: bool, terminal: bool) -> Result<()> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let _custody = if terminal {
        Some(echo::terminal_custody(root)?)
    } else {
        None
    };
    let native = root.join("native");
    let mut backup = root.join("backup");
    let mut legacy = root.join("legacy");
    let service = if terminal { "echo-tui" } else { "echo-service" };
    if terminal {
        for p in [&mut backup, &mut legacy] {
            safe(p, true)?;
            ensure!(
                fs::metadata(&*p)?.mode() & 0o077 == 0,
                "private terminal parent required"
            );
            p.push(service);
        }
    }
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
    if terminal {
        ensure!(
            state["installed"][service]
                == "1ef3c0e61e7450d3eadfbbb62e87ecd50693b964b82e304fae014ce93425b078"
                && state["data_paths"][service]
                    .as_str()
                    .is_some_and(|id| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())),
            "missing terminal binding"
        );
    }
    let initial = checked_snapshot(&legacy.join("state.json"), false, terminal)?;
    let old = backup.join("echo-observation-legacy.json");
    let (path, bytes) = if native_phase {
        ensure!(
            read(&old)? == initial && fs::metadata(&old)?.mode() & 0o077 == 0,
            "retired Echo snapshot drift"
        );
        let id = state["data_paths"][service]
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
            service,
            id,
            "runtime",
        ] {
            location.push(part);
            safe(&location, true)?;
        }
        (
            backup.join("echo-observation-native.json"),
            checked_snapshot(&location.join("state.json"), true, terminal)?,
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
