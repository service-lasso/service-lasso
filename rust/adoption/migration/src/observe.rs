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
    let files = if rollback {
        ensure!(scan(&backup)? == source, "source or backup drift");
        let edited = scan(&native)?;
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
