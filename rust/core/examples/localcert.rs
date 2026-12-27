#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn main() -> anyhow::Result<()> {
    use anyhow::ensure;
    use lasso_native::localcert::IsolatedStore;
    use std::{fs, os::unix::fs::symlink};
    let manifest = include_bytes!("../../../services/@localcert/service.json");
    let step = "generate-key-cert";
    let bin = std::env::current_exe()?;
    let custodian = bin
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lasso-process-custodian");
    let mut store = IsolatedStore::create(manifest, step)?;
    let data = store.data().to_owned();
    eprintln!("Private proof root: {}", data.parent().unwrap().display());
    ensure!(
        store
            .generate(manifest, "install-root-ca", &custodian)
            .is_err()
    );
    ensure!(store.generate(manifest, step, &custodian)? == 2);
    ensure!(store.generate(manifest, step, &custodian)? == 0);
    ensure!(store.generate(manifest, "generate-pfx", &custodian)? == 0);
    let key = data.join("mkcert.key");
    let held = data.parent().unwrap().join("held");
    fs::rename(&key, &held)?;
    ensure!(store.generate(manifest, step, &custodian).is_err());
    symlink(&held, &key)?;
    ensure!(store.generate(manifest, step, &custodian).is_err());
    fs::remove_file(&key)?;
    fs::rename(&held, &key)?;
    ensure!(store.generate(manifest, step, &custodian)? == 0);
    let private = data.parent().unwrap();
    let tools: Vec<_> = fs::read_dir(private.join("cache"))?
        .map(|row| row.unwrap().path().join("payload/mkcert"))
        .filter(|p| p.is_file())
        .collect();
    ensure!(tools.len() == 1);
    // The private cache belongs solely to this generated proof. Replacing
    // its tool must refuse even a no-op repeat, before any child can run.
    fs::rename(&tools[0], private.join("original-tool"))?;
    fs::write(&tools[0], b"unverified")?;
    ensure!(store.generate(manifest, step, &custodian).is_err());
    ensure!(fs::read(&tools[0])? == b"unverified");
    println!("{}", data.display());
    Ok(())
}
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn main() {
    panic!("Linux x64 proof only")
}
