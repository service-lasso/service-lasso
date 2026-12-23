//! Generated local-mode OpenObserve directories only. Preserve SQLite and WAL together.
use super::*;
use std::{collections::BTreeMap, os::unix::fs::MetadataExt};

type Tree = BTreeMap<PathBuf, Option<[u8; 32]>>;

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
                tree.insert(name, Some(digest.finalize().into()));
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

fn duplicate(source: &Path, dest: &Path, tree: &Tree) -> Result<()> {
    let pending = dest.with_extension("pending");
    fs::create_dir(&pending)?;
    for (name, hash) in tree {
        let target = pending.join(name);
        if hash.is_none() {
            fs::create_dir(target)?;
        } else {
            let mut out = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(target)?;
            let path = source.join(name);
            safe(&path, false)?;
            let mut input = fs::File::open(path)?.take(512 * 1024 * 1024 + 1);
            std::io::copy(&mut input, &mut out)?;
            out.sync_all()?;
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
