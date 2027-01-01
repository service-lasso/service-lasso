//! Generated-only flock study. No workspace admission or cache authority.
#![cfg(target_os = "linux")]
use cap_std::{ambient_authority, fs::Dir};
use lasso_state::{Error, FreshRootClaim};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

fn dir(path: &Path) -> Dir {
    Dir::open_ambient_dir(path, ambient_authority()).unwrap()
}
fn wait(child: &mut Child) -> std::io::Result<std::process::ExitStatus> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait()? {
            if Instant::now() >= end {
                return Err(std::io::Error::other("child timeout"));
            }
            return Ok(status);
        }
        if Instant::now() >= end {
            return Err(std::io::Error::other("child timeout"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn stop(child: &mut Child) -> std::io::Result<()> {
    if child.try_wait()?.is_none() {
        child.kill()?;
    }
    wait(child).map(|_| ())
}

#[test]
#[ignore = "only invoked by the generated parent control"]
fn claim_child() {
    let path = std::env::var_os("LASSO_2756_CLAIM_ROOT").unwrap();
    let path = Path::new(&path);
    let held = dir(path);
    match std::env::var("LASSO_2756_CLAIM_MODE").unwrap().as_str() {
        "deny" => assert!(
            matches!(FreshRootClaim::try_acquire(&held, path), Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock)
        ),
        "hold" => {
            let claim = FreshRootClaim::try_acquire(&held, path).unwrap();
            println!("CLAIM_HELD");
            std::io::stdout().flush().unwrap();
            let mut input = [0];
            std::io::stdin().read_exact(&mut input).unwrap();
            claim.release().unwrap();
        }
        _ => panic!("invalid generated mode"),
    }
}

struct Owned(Child);
impl Drop for Owned {
    fn drop(&mut self) {
        if stop(&mut self.0).is_err() {
            eprintln!("generated child cleanup unverified");
        }
    }
}
fn spawn(path: &Path, mode: &str) -> Owned {
    Owned(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "claim_child", "--ignored", "--nocapture"])
            .env("LASSO_2756_CLAIM_ROOT", path)
            .env("LASSO_2756_CLAIM_MODE", mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    )
}
fn holder(root: &Path) -> Owned {
    let mut child = spawn(root, "hold");
    let output = child.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut sent = false;
        for line in BufReader::new(output)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if !sent && line.ends_with("CLAIM_HELD") {
                let _ = tx.send(());
                sent = true;
            }
        }
    });
    assert!(
        rx.recv_timeout(Duration::from_secs(5)).is_ok(),
        "generated child unavailable"
    );
    child
}

#[test]
fn generated_independent_claim_and_replacement() {
    let temp = tempfile::tempdir().unwrap().keep();
    let root = temp.join("root");
    fs::create_dir(&root).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let held = dir(&root);
    let claim = FreshRootClaim::try_acquire(&held, &root).unwrap();
    assert!(
        matches!(FreshRootClaim::try_acquire(&held, &root), Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
    let mut denied = spawn(&root, "deny");
    assert!(wait(&mut denied.0).unwrap().success());
    claim.release().unwrap();
    let mut child = holder(&root);
    assert!(
        matches!(FreshRootClaim::try_acquire(&held, &root), Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
    child.0.stdin.take().unwrap().write_all(b"x").unwrap();
    assert!(wait(&mut child.0).unwrap().success());
    let mut killed = holder(&root);
    assert!(
        matches!(FreshRootClaim::try_acquire(&held, &root), Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
    killed.0.kill().unwrap();
    assert!(!wait(&mut killed.0).unwrap().success());
    let claim = FreshRootClaim::try_acquire(&held, &root).unwrap();
    fs::rename(&root, temp.join("original")).unwrap();
    fs::create_dir(&root).unwrap();
    assert!(matches!(claim.verify(), Err(Error::UnsafePath)));
    assert!(matches!(claim.release(), Err(Error::UnsafePath)));
    let original = temp.join("original");
    let reacquired = FreshRootClaim::try_acquire(&held, &original).unwrap();
    reacquired.release().unwrap();
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    assert_eq!(fs::read_dir(temp.join("original")).unwrap().count(), 0);
}
