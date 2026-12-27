#![cfg(target_os = "linux")]
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn private(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn refuse(root: &Path, returning: bool) {
    let cmd = if returning {
        "observe-return"
    } else {
        "observe-import"
    };
    let out = Command::new(env!("CARGO_BIN_EXE_lasso-migration-rehearsal"))
        .env_clear()
        .env("PATH", "")
        .arg(root)
        .arg(cmd)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("invalid metadata"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let forbidden = if returning {
        &["return", "return.pending"][..]
    } else {
        &["native", "native.pending", "backup", "backup.pending"][..]
    };
    for entry in forbidden {
        assert!(!root.join(entry).try_exists().unwrap());
    }
}

#[test]
fn damaged_sqlite_never_publishes_a_destination() {
    let work = tempfile::Builder::new()
        .prefix("lasso-migration-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let root = work.keep();
    eprintln!(
        "OpenObserve trial (retained on failure): {}",
        root.display()
    );
    let root = root.canonicalize().unwrap();
    fs::write(root.join("REHEARSAL"), b"generated-only-v1\n").unwrap();
    fs::write(root.join("store.lock"), []).unwrap();
    private(&root.join("REHEARSAL"), 0o600);
    private(&root.join("store.lock"), 0o600);
    let db_dir = root.join("legacy/db");
    let db = db_dir.join("metadata.sqlite");
    for dir in ["legacy", "legacy/db", "legacy/wal"] {
        fs::create_dir(root.join(dir)).unwrap();
        private(&root.join(dir), 0o700);
    }
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch("PRAGMA page_size=4096; CREATE TABLE other(n);")
        .unwrap();
    private(&db, 0o600);
    refuse(&root, false);
    conn.execute_batch(
        "CREATE TABLE meta(n); CREATE TABLE file_list(n); INSERT INTO meta VALUES(1);",
    )
    .unwrap();
    drop(conn);
    let valid = fs::read(&db).unwrap();
    let mut corrupt = valid.clone();
    // The second page is a table root. Keep the header and file size intact.
    corrupt[4096] = 0;
    for data in [&valid[..16], corrupt.as_slice()] {
        fs::write(&db, data).unwrap();
        refuse(&root, false);
        assert_eq!(fs::read(&db).unwrap(), data);
    }
    fs::write(&db, &valid).unwrap();
    for suffix in ["wal", "shm", "journal"] {
        let sidecar = db_dir.join(format!("metadata.sqlite-{suffix}"));
        fs::write(&sidecar, b"partial").unwrap();
        private(&sidecar, 0o600);
        refuse(&root, false);
        assert_eq!(fs::read(&sidecar).unwrap(), b"partial");
        fs::remove_file(sidecar).unwrap();
    }
    // SQLite can ignore a partial last frame even when the older database
    // passes integrity_check. Require every supplied WAL byte to be admitted.
    let wal = db_dir.join("metadata.sqlite-wal");
    let writer = rusqlite::Connection::open(&db).unwrap();
    writer
        .execute_batch(
            "PRAGMA journal_mode=WAL; INSERT INTO meta VALUES(2); INSERT INTO meta VALUES(3);",
        )
        .unwrap();
    let base = fs::read(&db).unwrap();
    let mut frames = fs::read(&wal).unwrap();
    assert!(frames.len() > 32 + 4096 + 24);
    drop(writer);
    fs::write(&db, &base).unwrap();
    frames.pop();
    fs::write(&wal, &frames).unwrap();
    private(&wal, 0o600);
    refuse(&root, false);
    assert_eq!(fs::read(&wal).unwrap(), frames);
    assert_eq!(fs::read(&db).unwrap(), base);
    fs::remove_file(wal).unwrap();
    fs::write(&db, &valid).unwrap();
    for name in ["backup", "native"] {
        let copy = root.join(name);
        for dir in [&copy, &copy.join("db"), &copy.join("wal")] {
            fs::create_dir(dir).unwrap();
            private(dir, 0o700);
        }
        fs::copy(&db, copy.join("db/metadata.sqlite")).unwrap();
    }
    let native = root.join("native/db/metadata.sqlite");
    fs::write(&native, &corrupt).unwrap();
    refuse(&root, true);
    assert_eq!(fs::read(&native).unwrap(), corrupt);
    assert_eq!(fs::read(&db).unwrap(), valid);
    assert_eq!(
        fs::read(root.join("backup/db/metadata.sqlite")).unwrap(),
        valid
    );
    fs::remove_dir_all(root).unwrap();
}
