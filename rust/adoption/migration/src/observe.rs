//! Generated local-mode OpenObserve directories only. Preserve SQLite and WAL together.
use super::*;
use std::{collections::BTreeMap, os::unix::fs::MetadataExt};

type Tree = BTreeMap<PathBuf, Option<(u64, [u8; 32])>>;

fn scan(root: &Path) -> Result<Tree> {
    fn visit(base: &Path, dir: &Path, tree: &mut Tree, bytes: &mut u64) -> Result<()> {
        safe(dir, true)?;
        ensure!(
            fs::metadata(dir)?.mode() & 0o077 == 0,
            "private store required"
        );
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let name = path.strip_prefix(base)?.to_owned();
            ensure!(
                tree.len() < 2048 && name.components().count() <= 16,
                "store limit"
            );
            let meta = fs::symlink_metadata(&path)?;
            safe(&path, meta.is_dir())?;
            ensure!(meta.mode() & 0o077 == 0, "private store required");
            if meta.is_dir() {
                tree.insert(name, None);
                visit(base, &path, tree, bytes)?;
            } else {
                ensure!(meta.len() <= 512 * 1024 * 1024 - *bytes, "store too large");
                *bytes += meta.len();
                let mut digest = Sha256::new();
                let count = std::io::copy(
                    &mut fs::File::open(&path)?.take(meta.len() + 1),
                    &mut digest,
                )?;
                ensure!(count == meta.len(), "store changed");
                tree.insert(name, Some((count, digest.finalize().into())));
            }
        }
        Ok(())
    }
    let mut tree = Tree::new();
    visit(root, root, &mut tree, &mut 0)?;
    ensure!(
        tree.get(Path::new("db/metadata.sqlite"))
            .is_some_and(Option::is_some)
            && tree.get(Path::new("wal")).is_some_and(Option::is_none),
        "incomplete store"
    );
    let mut header = [0; 16];
    fs::File::open(root.join("db/metadata.sqlite"))?.read_exact(&mut header)?;
    ensure!(&header == b"SQLite format 3\0", "invalid metadata");
    Ok(tree)
}

// The scan caps the sum of these lengths. Never write even one byte beyond
// a scanned file's share, including when an input grows during the copy.
fn copy_exact(mut input: impl Read, output: &mut impl Write, length: u64) -> Result<()> {
    let copied = std::io::copy(&mut input.by_ref().take(length), output)?;
    ensure!(
        copied == length && input.read(&mut [0])? == 0,
        "store changed"
    );
    Ok(())
}

fn duplicate(source: &Path, dest: &Path, tree: &Tree) -> Result<()> {
    let pending = dest.with_extension("pending");
    fs::create_dir(&pending)?;
    for (name, hash) in tree {
        let target = pending.join(name);
        if let Some((length, _)) = hash {
            let mut out = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(target)?;
            let path = source.join(name);
            safe(&path, false)?;
            copy_exact(fs::File::open(path)?, &mut out, *length)?;
            out.sync_all()?;
        } else {
            fs::create_dir(target)?;
        }
    }
    ensure!(
        &scan(&pending)? == tree && &scan(source)? == tree,
        "copy drift"
    );
    ensure!(
        matches!(fs::symlink_metadata(dest),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
        "occupied destination"
    );
    fs::rename(pending, dest)?;
    fs::File::open(dest.parent().unwrap())?.sync_all()?;
    Ok(())
}

// Open only a disposable copy with SQLite. OpenObserve often leaves committed
// metadata in its SQLite WAL. A check of just the main file can silently see an
// older database. Rebuild the transient index, never trust or edit source SHM.
fn integrity(root: &Path, tree: &Tree) -> Result<()> {
    use rusqlite::{Connection, OpenFlags};
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let invalid = || anyhow::anyhow!("invalid metadata");
    let scratch = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()?;
    let copy = |name: &str| -> Result<Option<u64>> {
        let relative = Path::new("db").join(name);
        let Some(entry) = tree.get(&relative) else {
            return Ok(None);
        };
        let (length, digest) = entry.as_ref().ok_or_else(invalid)?;
        let source = root.join(&relative);
        safe(&source, false)?;
        let mut input = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(source)?;
        ensure!(input.metadata()?.is_file(), "invalid metadata");
        let mut output = OpenOptions::new()
            .create_new(true)
            .mode(0o600)
            .write(true)
            .open(scratch.path().join(name))?;
        let mut checked = Sha256::new();
        let mut block = [0u8; 16384];
        let mut remaining = *length;
        while remaining > 0 {
            let n = remaining.min(block.len() as u64) as usize;
            input.read_exact(&mut block[..n])?;
            checked.update(&block[..n]);
            output.write_all(&block[..n])?;
            remaining -= n as u64;
        }
        ensure!(
            input.read(&mut [0])? == 0 && <[u8; 32]>::from(checked.finalize()) == *digest,
            "copy drift"
        );
        Ok(Some(*length))
    };
    let bytes = copy("metadata.sqlite")?.ok_or_else(invalid)?;
    ensure!(bytes >= 512, "invalid metadata");
    let wal = copy("metadata.sqlite-wal")?.unwrap_or(0);
    ensure!(
        !tree.contains_key(Path::new("db/metadata.sqlite-journal")),
        "invalid metadata"
    );
    if let Some(entry) = tree.get(Path::new("db/metadata.sqlite-shm")) {
        let (size, _) = entry.as_ref().ok_or_else(invalid)?;
        ensure!(
            wal > 0 && *size > 0 && size % 32768 == 0,
            "invalid metadata"
        );
    }
    let db = Connection::open_with_flags(
        scratch.path().join("metadata.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(std::time::Duration::ZERO)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;")?;
    let page = u64::from(db.query_row("PRAGMA page_size", [], |r| r.get::<_, u32>(0))?);
    ensure!(
        page.is_power_of_two() && (512..=65536).contains(&page) && bytes.is_multiple_of(page),
        "invalid metadata"
    );
    if wal > 0 {
        // SQLite stops at a damaged or incomplete tail. Refuse if even one
        // supplied byte is outside the recovered committed frame sequence.
        let (busy, frames, written): (i64, i64, i64) =
            db.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
        ensure!(
            busy == 0
                && frames > 0
                && frames == written
                && wal == 32 + (frames as u64) * (24 + page),
            "invalid metadata"
        );
    }
    let result: String = db.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    ensure!(result == "ok", "invalid metadata");
    let tables: u32 = db.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN ('meta','file_list')",
        [],
        |r| r.get(0),
    )?;
    ensure!(tables == 2, "invalid metadata");
    db.close().map_err(|_| invalid())?;
    scratch.close()?;
    Ok(())
}

pub(super) fn transfer(root: &Path, rollback: bool) -> Result<()> {
    let lock_path = root.join("store.lock");
    safe(&lock_path, false)?;
    let lease = fs::File::open(lock_path)?;
    ensure!(lease.try_lock().is_ok(), "store owner active");
    let legacy = root.join("legacy");
    let backup = root.join("backup");
    let native = root.join("native");
    let returned = root.join("return");
    let source = scan(&legacy)?;
    integrity(&legacy, &source).map_err(|_| anyhow::anyhow!("invalid metadata"))?;
    let files = if rollback {
        ensure!(scan(&backup)? == source, "source or backup drift");
        let edited = scan(&native)?;
        integrity(&native, &edited).map_err(|_| anyhow::anyhow!("invalid metadata"))?;
        duplicate(&native, &returned, &edited)?;
        edited
    } else {
        for path in [&native, &backup] {
            ensure!(
                matches!(fs::symlink_metadata(path), Err(e) if e.kind()==std::io::ErrorKind::NotFound),
                "occupied destination"
            );
        }
        duplicate(&legacy, &backup, &source)?;
        duplicate(&legacy, &native, &source)?;
        source
    };
    println!(
        "{}",
        json!({"ok":true,"files":files.values().flatten().count()})
    );
    Ok(())
}

#[test]
fn growth_after_scan_never_exceeds_the_snapshot_budget() {
    let mut dest = Vec::new();
    copy_exact(&b"abc"[..], &mut dest, 3).unwrap();
    assert!(copy_exact(&b"defghi"[..], &mut dest, 2).is_err());
    assert_eq!(dest, b"abcde");
    assert!(copy_exact(&b"growth"[..], &mut dest, 0).is_err());
    assert_eq!(dest, b"abcde");
    assert!(copy_exact(&b""[..], &mut dest, 1).is_err());
}
