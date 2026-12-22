use super::*;

#[derive(Default)]
struct Trial;
impl Supervisor for Trial {
    fn drain(&mut self) -> Result<()> {
        Ok(())
    }
    fn launch(&mut self, path: &Path) -> Result<()> {
        ensure!(path.is_file(), "missing");
        Ok(())
    }
    fn validate(&mut self, _: &Release) -> Result<()> {
        Ok(())
    }
}
fn publish(f: &Fixture, up: &mut Updater, n: u64, data: &[u8]) -> PathBuf {
    let offer = f.sign(&f.release(n, data));
    let path = up.stage(&offer, data).unwrap();
    assert!(
        up.activate(&offer, &Policy::default(), true, &mut Trial)
            .unwrap()
    );
    path
}
#[test]
fn bounded_across_reopen_and_duplicate_content() {
    let f = Fixture::new();
    let mut paths = Vec::new();
    for n in 1..=100 {
        let mut up = f.open();
        let p = publish(&f, &mut up, n, format!("build-{n}").as_bytes());
        paths.push(p.clone());
        assert_eq!(up.active().unwrap(), Some(p.clone()));
        assert!(fs::read_dir(p.parent().unwrap()).unwrap().count() <= 3);
        if n >= 2 {
            assert!(paths[n as usize - 2].exists())
        }
    }
    let mut up = f.open();
    assert_eq!(publish(&f, &mut up, 101, b"build-99"), paths[98]);
    assert!(paths[99].exists());
    assert!(!paths[0].exists());
}
#[test]
fn foreign_and_modified_versions_survive() {
    let f = Fixture::new();
    let mut up = f.open();
    let path = publish(&f, &mut up, 1, b"first");
    let foreign = path.with_file_name(format!(
        "{}{}",
        "a".repeat(64),
        std::env::consts::EXE_SUFFIX
    ));
    fs::write(&foreign, b"foreign").unwrap();
    fs::remove_file(&path).unwrap();
    fs::write(&path, b"other").unwrap();
    // Restore the accepted file so the next two replacements can complete.
    fs::write(&path, b"first").unwrap();
    publish(&f, &mut up, 2, b"second");
    publish(&f, &mut up, 3, b"third");
    fs::write(&path, b"other").unwrap();
    publish(&f, &mut up, 4, b"fourth");
    assert_eq!(fs::read(&path).unwrap(), b"other");
    assert_eq!(fs::read(&foreign).unwrap(), b"foreign");
}
#[test]
fn interruption_and_undeletable_entries_bound_future_staging() {
    let f = Fixture::new();
    let mut up = f.open();
    let initial = publish(&f, &mut up, 1, b"baseline");
    for n in 2..=8 {
        let data = format!("staged-{n}");
        let path = up
            .stage(&f.sign(&f.release(n, data.as_bytes())), data.as_bytes())
            .unwrap();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
    }
    let e = f.sign(&f.release(9, b"hold"));
    assert!(up.stage(&e, &b"hold"[..]).is_err());
    assert_eq!(up.active().unwrap(), Some(initial.clone()));
    drop(up);
    let mut up = f.open();
    for path in fs::read_dir(initial.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
    {
        fs::remove_dir(path).unwrap()
    }
    assert!(up.stage(&e, &b"hold"[..]).is_ok());
    assert_eq!(up.active().unwrap(), Some(initial));
}
#[cfg(unix)]
#[test]
fn redirected_retired_member_is_preserved() {
    let f = Fixture::new();
    let mut up = f.open();
    let p = publish(&f, &mut up, 1, b"original");
    publish(&f, &mut up, 2, b"second");
    publish(&f, &mut up, 3, b"third");
    let external = f.dir.path().join("outside");
    fs::rename(&p, &external).unwrap();
    std::os::unix::fs::symlink(&external, &p).unwrap();
    publish(&f, &mut up, 4, b"fourth");
    assert!(p.is_symlink());
    assert_eq!(fs::read(external).unwrap(), b"original");
}
#[cfg(windows)]
#[test]
fn locked_retired_file_is_retried_after_reopen() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    let mut up = f.open();
    let p = publish(&f, &mut up, 1, b"original");
    publish(&f, &mut up, 2, b"second");
    publish(&f, &mut up, 3, b"third");
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&p)
        .unwrap();
    publish(&f, &mut up, 4, b"fourth");
    assert!(p.exists());
    drop(locked);
    drop(up);
    publish(&f, &mut f.open(), 5, b"fifth");
    assert!(!p.exists());
}
struct InterruptDownload(bool);
impl std::io::Read for InterruptDownload {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.0 {
            std::process::exit(72)
        }
        self.0 = true;
        buf[0] = 42;
        Ok(1)
    }
}
#[test]
fn stage_child() {
    let Some(path) = std::env::var_os("SL_RETENTION_CHILD") else {
        return;
    };
    let root = PathBuf::from(path);
    let key = fs::read(root.join("public")).unwrap().try_into().unwrap();
    let signed = serde_json::from_slice(&fs::read(root.join("offer")).unwrap()).unwrap();
    let mut up = Updater::open(
        &root.join("store"),
        Trust {
            keys: BTreeMap::from([("fixture".into(), key)]),
            revoked: BTreeSet::new(),
            channel: "stable".into(),
        },
    )
    .unwrap();
    let _ = up.stage(&signed, InterruptDownload(false));
    panic!("interruption was not reached")
}
#[test]
fn real_interruption_during_download_is_reconciled() {
    let f = Fixture::new();
    let signed = f.sign(&f.release(1, b"partial"));
    fs::write(f.dir.path().join("public"), f.signer.public_key().as_ref()).unwrap();
    fs::write(
        f.dir.path().join("offer"),
        serde_json::to_vec(&signed).unwrap(),
    )
    .unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "retention::stage_child"])
        .env("SL_RETENTION_CHILD", f.dir.path())
        .status()
        .unwrap();
    assert_eq!(result.code(), Some(72));
    let versions = f.root().join(".service-lasso/native-state/versions");
    assert_eq!(fs::read_dir(&versions).unwrap().count(), 1);
    let mut up = f.open();
    up.stage(&signed, &b"partial"[..]).unwrap();
    assert_eq!(fs::read_dir(versions).unwrap().count(), 1);
}
