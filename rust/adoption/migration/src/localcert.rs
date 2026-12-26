//! Bounded private files for the generated certificate rehearsal.
//! The external standard-format reader checks key and certificate identity.
use super::*;
use std::{
    collections::BTreeMap,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
};

const FILES: [&str; 5] = [
    "rootCA.pem",
    "rootCA-key.pem",
    "mkcert.key",
    "mkcert.pem",
    "mkcert.pfx",
];
type Store = BTreeMap<&'static str, Vec<u8>>;

fn snapshot(dir: &Path) -> Result<Store> {
    safe(dir, true)?;
    ensure!(
        fs::metadata(dir)?.mode() & 0o077 == 0,
        "private directory required"
    );
    ensure!(
        fs::read_dir(dir)?.take(FILES.len() + 1).count() == FILES.len(),
        "unexpected file set"
    );
    let mut store = Store::new();
    for name in FILES {
        let path = dir.join(name);
        safe(&path, false)?;
        let info = fs::metadata(&path)?;
        ensure!(
            info.mode() & 0o077 == 0 && (1..=65536).contains(&info.len()),
            "invalid material"
        );
        store.insert(name, read(&path)?);
    }
    Ok(store)
}
fn copy(dir: &Path, dest: &Path, store: &Store) -> Result<()> {
    let stage = dest.with_extension("pending");
    fs::DirBuilder::new().mode(0o700).create(&stage)?;
    for (name, bytes) in store {
        let mut output = OpenOptions::new()
            .create_new(true)
            .mode(0o600)
            .write(true)
            .open(stage.join(name))?;
        output.write_all(bytes)?;
        output.sync_all()?;
    }
    ensure!(
        &snapshot(&stage)? == store && &snapshot(dir)? == store,
        "material drift"
    );
    ensure!(
        matches!(fs::symlink_metadata(dest),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
        "occupied destination"
    );
    fs::rename(stage, dest)?;
    fs::File::open(dest.parent().unwrap())?.sync_all()?;
    Ok(())
}
pub(super) fn transfer(root: &Path, rollback: bool) -> Result<()> {
    let legacy = root.join("legacy");
    let backup = root.join("backup");
    let native = root.join("native");
    let store = snapshot(&legacy)?;
    if rollback {
        ensure!(store == snapshot(&backup)?, "backup drift");
        let edited = snapshot(&native)?;
        for name in ["rootCA.pem", "rootCA-key.pem"] {
            ensure!(store[name] == edited[name], "authority drift");
        }
        copy(&native, &root.join("return"), &edited)?;
    } else {
        ensure!(
            matches!(fs::symlink_metadata(&native),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
            "occupied destination"
        );
        copy(&legacy, &backup, &store)?;
        copy(&legacy, &native, &store)?;
    }
    println!("{}", json!({"ok":true,"files":store.len()}));
    Ok(())
}
