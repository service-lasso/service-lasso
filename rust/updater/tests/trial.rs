use anyhow::{Result, ensure};
use lasso_updater::*;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

struct Fixture {
    dir: tempfile::TempDir,
    signer: Ed25519KeyPair,
    trust: Trust,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        drop(lasso_state::create_private_workspace(dir.path().join("store")).unwrap());
        let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let signer = Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
        let trust = Trust {
            keys: BTreeMap::from([(
                "fixture".into(),
                signer.public_key().as_ref().try_into().unwrap(),
            )]),
            revoked: BTreeSet::new(),
            channel: "stable".into(),
        };
        Self { dir, signer, trust }
    }
    fn root(&self) -> PathBuf {
        self.dir.path().join("store")
    }
    fn open(&self) -> Updater {
        Updater::open(&self.root(), self.trust.clone()).unwrap()
    }
    fn release(&self, sequence: u64, data: &[u8]) -> Release {
        let issued = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        Release {
            product: "service-lasso-core-api".into(),
            repository: "service-lasso/service-lasso".into(),
            host: host(),
            channel: "stable".into(),
            version: sequence.to_string(),
            sequence,
            source_commit: "a".repeat(40),
            state_schema: 1,
            protocol: 1,
            issued,
            expires: issued + 600,
            size: data.len() as u64,
            sha256: format!("{:x}", Sha256::digest(data)),
            url: format!(
                "https://github.com/service-lasso/service-lasso/releases/download/{sequence}/lasso-api-{}{}",
                host(),
                std::env::consts::EXE_SUFFIX
            ),
        }
    }
    fn sign(&self, r: &Release) -> Envelope {
        let payload = serde_json::to_string(r).unwrap();
        let signature = self.signer.sign(payload.as_bytes()).as_ref().to_vec();
        Envelope {
            key: "fixture".into(),
            payload,
            signature,
        }
    }
}
#[derive(Default)]
struct Owner {
    child: Option<Child>,
    active: Option<PathBuf>,
    deny: bool,
}
impl Supervisor for Owner {
    fn drain(&mut self) -> Result<()> {
        if let Some(mut child) = self.child.take() {
            child.stdin.take();
            child.wait()?;
        }
        self.active = None;
        Ok(())
    }
    fn launch(&mut self, path: &Path) -> Result<()> {
        ensure!(!self.deny, "trial host unavailable");
        self.child = Some(
            Command::new(path)
                .env_clear()
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?,
        );
        self.active = Some(path.to_owned());
        Ok(())
    }
    fn validate(&mut self, _: &Release) -> Result<()> {
        let child = self.child.as_mut().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line)?;
        ensure!(line.trim() == "ready", "missing readiness");
        thread::sleep(Duration::from_millis(180));
        ensure!(child.try_wait()?.is_none(), "trial died");
        Ok(())
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.drain();
    }
}
fn good() -> Vec<u8> {
    fs::read(env!("CARGO_BIN_EXE_trial-good")).unwrap()
}
fn bad() -> Vec<u8> {
    fs::read(env!("CARGO_BIN_EXE_trial-bad")).unwrap()
}
#[test]
fn admission_and_automatic_policy() {
    let f = Fixture::new();
    let mut up = f.open();
    let mut r = f.release(1, b"abcdef");
    let e = f.sign(&r);
    assert!(up.inspect(&e).is_ok());
    let mut corrupt = e.clone();
    corrupt.signature[0] ^= 1;
    assert!(up.inspect(&corrupt).is_err());
    for field in [
        "host",
        "channel",
        "repository",
        "url",
        "product",
        "sourceCommit",
        "protocol",
        "stateSchema",
        "expires",
    ] {
        let mut v = serde_json::to_value(&r).unwrap();
        v[field] = if v[field].is_number() {
            0.into()
        } else {
            "other".into()
        };
        assert!(
            up.inspect(&f.sign(&serde_json::from_value(v).unwrap()))
                .is_err(),
            "{field}"
        );
    }
    assert!(up.stage(&e, &b"abc"[..]).is_err());
    assert!(up.stage(&e, &b"abcdefg"[..]).is_err());
    assert!(up.stage(&e, &b"xxxxxx"[..]).is_err());
    up.stage(&e, &b"abcdef"[..]).unwrap();
    r.sha256 = "b".repeat(64);
    assert!(up.inspect(&f.sign(&r)).is_err());
    let mut policy = Policy::default();
    assert!(!policy.permits("1", 0, false));
    policy.automatic = true;
    policy.window = Some((1380, 60));
    assert!(policy.permits("1", 0, false));
    assert!(!policy.permits("1", 3600, false));
    policy.pin = Some("2".into());
    assert!(!policy.permits("1", 0, true));
    policy.pin = None;
    policy.paused = true;
    assert!(!policy.permits("1", 0, true));
    policy.paused = false;
    policy.package_managed = true;
    assert!(!policy.permits("1", 0, true));
    drop(up);
    let mut trust = f.trust.clone();
    trust.revoked.insert("fixture".into());
    assert!(
        Updater::open(&f.root(), trust)
            .unwrap()
            .inspect(&e)
            .is_err()
    );
}
#[test]
fn offline_rollback_after_readiness_and_quarantine() {
    let f = Fixture::new();
    let mut up = f.open();
    let mut owner = Owner::default();
    let data = good();
    let e = f.sign(&f.release(1, &data));
    let known = up.stage(&e, data.as_slice()).unwrap();
    assert!(
        up.activate(&e, &Policy::default(), true, &mut owner)
            .unwrap()
    );
    let data = bad();
    let next = f.sign(&f.release(2, &data));
    up.stage(&next, data.as_slice()).unwrap();
    assert!(
        !up.activate(&next, &Policy::default(), false, &mut owner)
            .unwrap()
    );
    assert_eq!(owner.active.as_ref(), Some(&known));
    let policy = Policy {
        automatic: true,
        ..Default::default()
    };
    assert!(up.activate(&next, &policy, false, &mut owner).is_err());
    assert_eq!(owner.active, Some(known.clone()));
    assert!(owner.child.as_mut().unwrap().try_wait().unwrap().is_none());
    drop(up);
    let up = f.open();
    assert_eq!(up.active().unwrap(), Some(known));
    assert!(up.inspect(&next).is_err());
    assert!(up.inspect(&e).is_err());
}
#[test]
fn failed_restore_blocks_until_reconciled() {
    let f = Fixture::new();
    let mut up = f.open();
    let mut owner = Owner::default();
    let data = good();
    let e = f.sign(&f.release(1, &data));
    let known = up.stage(&e, data.as_slice()).unwrap();
    up.activate(&e, &Policy::default(), true, &mut owner)
        .unwrap();
    let data = bad();
    let next = f.sign(&f.release(2, &data));
    up.stage(&next, data.as_slice()).unwrap();
    owner.deny = true;
    assert!(
        up.activate(&next, &Policy::default(), true, &mut owner)
            .is_err()
    );
    assert!(up.active().is_err());
    drop(up);
    let mut up = f.open();
    assert!(up.active().is_err());
    owner.deny = false;
    up.recover(&mut owner).unwrap();
    assert_eq!(up.active().unwrap(), Some(known));
}

struct Interrupted;
impl Supervisor for Interrupted {
    fn drain(&mut self) -> Result<()> {
        if std::env::var("SL_TRIAL_POINT").unwrap() == "drain" {
            std::process::exit(71)
        }
        Ok(())
    }
    fn launch(&mut self, _: &Path) -> Result<()> {
        if std::env::var("SL_TRIAL_POINT").unwrap() == "switch" {
            std::process::exit(71)
        }
        Ok(())
    }
    fn validate(&mut self, _: &Release) -> Result<()> {
        std::process::exit(71)
    }
}
#[test]
fn interruption_child() {
    let Some(directory) = std::env::var_os("SL_TRIAL_ROOT") else {
        return;
    };
    let root = PathBuf::from(directory);
    let key = fs::read(root.join("public")).unwrap().try_into().unwrap();
    let envelope = serde_json::from_slice(&fs::read(root.join("envelope")).unwrap()).unwrap();
    let mut up = Updater::open(
        &root.join("store"),
        Trust {
            keys: BTreeMap::from([("fixture".into(), key)]),
            revoked: BTreeSet::new(),
            channel: "stable".into(),
        },
    )
    .unwrap();
    up.activate(&envelope, &Policy::default(), true, &mut Interrupted)
        .unwrap();
    panic!("missing interruption")
}
#[test]
fn power_loss_before_commit_preserves_separate_accepted_writes() {
    for point in ["drain", "switch", "validate"] {
        let f = Fixture::new();
        let mut owner = Owner::default();
        let mut up = f.open();
        let data = good();
        let e = f.sign(&f.release(1, &data));
        let path = up.stage(&e, data.as_slice()).unwrap();
        up.activate(&e, &Policy::default(), true, &mut owner)
            .unwrap();
        let data = bad();
        let next = f.sign(&f.release(2, &data));
        up.stage(&next, data.as_slice()).unwrap();
        fs::write(f.dir.path().join("public"), f.signer.public_key().as_ref()).unwrap();
        fs::write(
            f.dir.path().join("envelope"),
            serde_json::to_vec(&next).unwrap(),
        )
        .unwrap();
        drop(up);
        owner.drain().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "interruption_child"])
            .env("SL_TRIAL_ROOT", f.dir.path())
            .env("SL_TRIAL_POINT", point)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(71));
        let work = f.dir.path().join("workspace");
        let mut workspace = lasso_state::create_private_workspace(&work).unwrap();
        workspace
            .commit(
                0,
                vec![lasso_state::Change::put("user", serde_json::json!("newer"))],
            )
            .unwrap();
        let mut up = f.open();
        assert!(up.active().is_err());
        up.recover(&mut owner).unwrap();
        assert_eq!(up.active().unwrap(), Some(path));
        assert!(up.inspect(&next).is_err());
        assert_eq!(
            workspace.read("user").unwrap(),
            Some(serde_json::json!("newer"))
        );
    }
}
#[test]
fn notification_never_fetches_and_allowed_offer_activates() {
    let f = Fixture::new();
    let mut owner = Owner::default();
    let mut up = f.open();
    let mut bytes = good();
    let first = f.sign(&f.release(1, &bytes));
    up.stage(&first, bytes.as_slice()).unwrap();
    up.activate(&first, &Policy::default(), true, &mut owner)
        .unwrap();
    // A distinct signed copy of the same fixture with an inert trailing build marker.
    bytes.extend_from_slice(b"second-release");
    let second = f.sign(&f.release(2, &bytes));
    assert_eq!(
        up.apply_offer(
            &second,
            &Policy::default(),
            |_| panic!("implicit download"),
            &mut owner
        )
        .unwrap(),
        Outcome::Available("2".into())
    );
    let policy = Policy {
        automatic: true,
        ..Default::default()
    };
    assert_eq!(
        up.apply_offer(
            &second,
            &policy,
            |_| Ok(Box::new(std::io::Cursor::new(bytes))),
            &mut owner
        )
        .unwrap(),
        Outcome::Activated("2".into())
    );
    assert_eq!(
        up.apply_offer(
            &second,
            &policy,
            |_| panic!("duplicate download"),
            &mut owner
        )
        .unwrap(),
        Outcome::Current
    );
}
#[test]
fn deferred_and_current_offers_raise_the_durable_sequence_floor() {
    let f = Fixture::new();
    let mut owner = Owner::default();
    let mut up = f.open();
    let bytes = good();
    let e = f.sign(&f.release(1, &bytes));
    up.stage(&e, bytes.as_slice()).unwrap();
    up.activate(&e, &Policy::default(), true, &mut owner)
        .unwrap();
    for (seq, data, expected) in [
        (
            10,
            b"not downloaded".as_slice(),
            Outcome::Available("10".into()),
        ),
        (20, bytes.as_slice(), Outcome::Current),
    ] {
        let offer = f.sign(&f.release(seq, data));
        assert_eq!(
            up.apply_offer(
                &offer,
                &Policy::default(),
                |_| panic!("unexpected fetch"),
                &mut owner
            )
            .unwrap(),
            expected
        );
        drop(up);
        up = f.open();
        for n in [seq - 1, seq] {
            let lower = f.sign(&f.release(n, b"other"));
            assert!(
                up.apply_offer(
                    &lower,
                    &Policy {
                        automatic: true,
                        ..Default::default()
                    },
                    |_| panic!("stale download"),
                    &mut owner
                )
                .is_err()
            );
        }
    }
}
#[test]
fn failed_initial_selection_leaves_no_candidate_running() {
    let f = Fixture::new();
    let mut owner = Owner::default();
    let mut up = f.open();
    let data = bad();
    let e = f.sign(&f.release(1, &data));
    up.stage(&e, data.as_slice()).unwrap();
    assert!(
        up.activate(&e, &Policy::default(), true, &mut owner)
            .is_err()
    );
    assert!(owner.child.is_none());
    assert!(up.active().unwrap().is_none());
    assert!(up.inspect(&e).is_err());
}

#[test]
fn inaccessible_candidate_and_interrupted_staging_leave_the_old_process_running() {
    let f = Fixture::new();
    let mut up = f.open();
    let mut owner = Owner::default();
    let data = good();
    let baseline = f.sign(&f.release(1, &data));
    let known = up.stage(&baseline, data.as_slice()).unwrap();
    up.activate(&baseline, &Policy::default(), true, &mut owner)
        .unwrap();
    let pid = owner.child.as_ref().unwrap().id();
    let candidate = bad();
    let next = f.sign(&f.release(2, &candidate));
    assert!(up.stage(&next, &candidate[..candidate.len() / 2]).is_err());
    let path = up.stage(&next, candidate.as_slice()).unwrap();
    // A real Windows sharing violation must be detected before drain.
    #[cfg(windows)]
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap()
    };
    #[cfg(unix)]
    {
        fs::rename(&path, path.with_extension("held")).unwrap();
        fs::create_dir(&path).unwrap();
    }
    assert!(
        up.activate(&next, &Policy::default(), true, &mut owner)
            .is_err()
    );
    assert_eq!(up.active().unwrap(), Some(known));
    assert_eq!(owner.child.as_ref().unwrap().id(), pid);
    assert!(owner.child.as_mut().unwrap().try_wait().unwrap().is_none());
    #[cfg(windows)]
    drop(held);
    #[cfg(unix)]
    {
        fs::remove_dir(&path).unwrap();
        fs::rename(path.with_extension("held"), &path).unwrap();
    }
    assert_eq!(up.stage(&next, candidate.as_slice()).unwrap(), path);
}

#[test]
fn repeated_post_commit_exits_restore_verified_previous_across_reopen() {
    post_commit(false)
}
#[test]
fn missing_previous_blocks_post_commit_rollback_across_reopen() {
    post_commit(true)
}
fn post_commit(remove_prior: bool) {
    let f = Fixture::new();
    let mut owner = Owner::default();
    let mut up = f.open();
    let mut bytes = good();
    let original = f.sign(&f.release(1, &bytes));
    let known = up.stage(&original, bytes.as_slice()).unwrap();
    up.activate(&original, &Policy::default(), true, &mut owner)
        .unwrap();
    bytes.extend_from_slice(b"distinct fixture");
    let next = f.sign(&f.release(2, &bytes));
    let candidate = up.stage(&next, bytes.as_slice()).unwrap();
    let auto = Policy {
        automatic: true,
        ..Default::default()
    };
    assert!(up.activate(&next, &auto, false, &mut owner).unwrap());
    assert!(!up.worker_exited(&Policy::default(), &mut owner).unwrap());
    for _ in 0..2 {
        owner.drain().unwrap();
        assert!(!up.worker_exited(&auto, &mut owner).unwrap());
        drop(up);
        up = f.open();
        assert_eq!(up.active().unwrap().as_ref(), Some(&candidate));
        owner.launch(&candidate).unwrap();
    }
    owner.drain().unwrap();
    if remove_prior {
        let held = f.dir.path().join("held");
        fs::rename(&known, &held).unwrap();
        assert!(up.worker_exited(&auto, &mut owner).is_err());
        assert!(up.active().is_err());
        drop(up);
        up = f.open();
        assert!(up.active().is_err());
        assert!(up.recover(&mut owner).is_err());
        assert!(owner.active.is_none());
        fs::rename(held, &known).unwrap();
        up.recover(&mut owner).unwrap();
    } else {
        assert!(up.worker_exited(&auto, &mut owner).unwrap());
    }
    assert_eq!(owner.active, Some(known.clone()));
    drop(up);
    let up = f.open();
    assert_eq!(up.active().unwrap(), Some(known));
    assert!(up.inspect(&next).is_err());
    assert!(up.inspect(&original).is_err());
}
#[path = "trial/retention.rs"]
mod retention;
