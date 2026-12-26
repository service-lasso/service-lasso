//! Dedicated, stopped Echo event stores only. No generic caller-selected SQL or paths.
use super::*;
use anyhow::Context;
use rusqlite::{Connection, OpenFlags};
type Event = (i64, String, String, String);
struct Snapshot {
    _connection: Connection,
    bytes: Vec<u8>,
    rows: Vec<Event>,
}
fn no_sidecars(path: &Path) -> Result<()> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let file = path.with_file_name(format!("echo.sqlite{suffix}"));
        ensure!(
            matches!(fs::symlink_metadata(file),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
            "pending database sidecar"
        );
    }
    Ok(())
}
fn snapshot(path: &Path) -> Result<Snapshot> {
    no_sidecars(path)?;
    safe(path, false)?;
    ensure!(
        fs::metadata(path)?.len() <= 262144,
        "oversized echo database"
    );
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(std::time::Duration::ZERO)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; BEGIN EXCLUSIVE;")?;
    no_sidecars(path)?;
    let scalar = |sql| db.query_row(sql, [], |r| r.get::<_, String>(0));
    ensure!(
        scalar("PRAGMA journal_mode")? == "delete",
        "unsupported journal mode"
    );
    ensure!(
        scalar("PRAGMA integrity_check")? == "ok",
        "database integrity failed"
    );
    let mut ddl = db.prepare("SELECT sql FROM sqlite_schema WHERE name != 'sqlite_sequence'")?;
    let definitions = ddl
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(ddl);
    ensure!(
        definitions.len() == 1
            && definitions[0]
                .split_whitespace()
                .collect::<String>().eq_ignore_ascii_case("createtableevents(idintegerprimarykeyautoincrement,kindtextnotnull,detailtextnotnull,created_attextnotnull)"),
        "unsupported Echo schema"
    );
    let mut stmt = db.prepare("SELECT id,kind,detail,created_at FROM events ORDER BY id")?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<Vec<Event>>>()?;
    drop(stmt);
    ensure!(!rows.is_empty(), "empty event fixture");
    // Read through SQLite's own connection so a second descriptor cannot release its POSIX locks.
    let bytes = db.serialize(rusqlite::MAIN_DB)?.to_vec();
    ensure!(bytes.len() <= 262144, "oversized snapshot");
    Ok(Snapshot {
        _connection: db,
        bytes,
        rows,
    })
}
fn publish_once(path: &Path, bytes: &[u8]) -> Result<()> {
    no_sidecars(path)?;
    match fs::symlink_metadata(path) {
        Ok(_) => ensure!(read(path)? == bytes, "divergent database destination"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => publish(path, bytes, None)?,
        Err(e) => return Err(e.into()),
    }
    ensure!(read(path)? == bytes, "database copy mismatch");
    Ok(())
}
fn inventory(folder: &Path, allowed: &[&str]) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        ensure!(
            allowed.iter().any(|name| entry.file_name() == *name),
            "unmapped Echo member"
        );
        safe(&entry.path(), false)?;
    }
    Ok(())
}

fn retired(owner: &Path, backup: &Path, native: bool, terminal: bool) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let archived = backup.join(if native {
        "echo-observation-native.json"
    } else {
        "echo-observation-legacy.json"
    });
    let expected = echo_snapshot::checked_snapshot(&owner.join("state.json"), native, terminal)?;
    ensure!(
        read(&archived)? == expected && fs::metadata(&archived)?.mode() & 0o077 == 0,
        "retired Echo snapshot drift"
    );
    Ok(())
}

pub(super) fn transfer(root: &Path, returning: bool, terminal: bool) -> Result<()> {
    let native = root.join("native");
    safe(&native, true)?;
    let ws = Workspace::open(&native)?;
    let state = ws.read("lifecycle-v1")?.context("no configured runtime")?;
    ensure!(
        state["phase"] == "stopped"
            && state["desired"] == json!([])
            && state["owners"] == json!({}),
        "active native service"
    );
    let service = if terminal { "echo-tui" } else { "echo-service" };
    let key = state["data_paths"][service]
        .as_str()
        .context("no configured Echo")?;
    ensure!(
        key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid runtime path"
    );
    let mut dir = native;
    for part in [
        ".service-lasso",
        "native-state",
        "services",
        "run",
        service,
        key,
        "runtime",
    ] {
        dir.push(part);
        safe(&dir, true)?;
    }
    let db = dir.join("echo.sqlite");
    let store = |name: &str| -> Result<PathBuf> {
        let mut path = root.join(name);
        safe(&path, true)?;
        if terminal {
            path.push(service);
            safe(&path, true)?;
        }
        Ok(path)
    };
    let legacy = store("legacy")?;
    let old = store("return")?;
    let archive = store("backup")?;
    let backup = archive.join("echo.sqlite");
    for folder in [&legacy, &dir, &archive, &old] {
        no_sidecars(&folder.join("echo.sqlite"))?;
    }
    const OWNER: &[&str] = &["echo.sqlite", "state.json", "echo.log"];
    inventory(&legacy, OWNER)?;
    // The HTTP catalog also materializes two setup files. Neither crosses owners.
    let mut runtime = vec!["echo.sqlite"];
    if returning {
        runtime.extend(["state.json", "echo.log"]);
    }
    if !terminal {
        runtime.extend(["install.txt", "config.json"]);
    }
    inventory(&dir, &runtime)?;
    inventory(&old, if returning { &["echo.sqlite"] } else { &[] })?;
    inventory(
        &archive,
        if returning {
            &[
                "echo.sqlite",
                "echo-observation-legacy.json",
                "echo-observation-native.json",
            ]
        } else {
            &["echo.sqlite", "echo-observation-legacy.json"]
        },
    )?;
    retired(&legacy, &archive, false, terminal)?;
    if returning {
        retired(&dir, &archive, true, terminal)?;
    }
    let source = snapshot(&legacy.join("echo.sqlite"))?;
    if returning {
        ensure!(read(&backup)? == source.bytes, "source or backup drift");
        let current = snapshot(&db)?;
        ensure!(
            current.rows.len() > source.rows.len() && current.rows.starts_with(&source.rows),
            "lost or conflicting event history"
        );
        publish_once(&old.join("echo.sqlite"), &current.bytes)?;
        println!(
            "{}",
            json!({"restored":current.rows.len(),"digest":hash(&current.bytes)})
        );
    } else {
        if db.try_exists()? {
            ensure!(read(&db)? == source.bytes, "divergent database destination");
        }
        publish_once(&backup, &source.bytes)?;
        publish_once(&db, &source.bytes)?;
        println!(
            "{}",
            json!({"imported":source.rows.len(),"digest":hash(&source.bytes)})
        );
    }
    Ok(())
}
