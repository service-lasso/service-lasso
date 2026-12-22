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
