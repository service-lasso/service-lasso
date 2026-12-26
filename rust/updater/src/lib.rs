//! Dedicated native installation, separate from catalog and user workspace authority.
use anyhow::{Context, Result, bail, ensure};
use lasso_state::{Change, Workspace, decode_bounded_json};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub mod bundle;
mod retention;
const KEY: &str = "core-update-v1";
const MAX: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Release {
    pub product: String,
    pub channel: String,
    pub sequence: u64,
    pub version: String,
    pub source_commit: String,
    pub repository: String,
    pub host: String,
    pub state_schema: u32,
    pub protocol: u32,
    pub issued: u64,
    pub expires: u64,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}
pub fn host() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
#[derive(Clone)]
pub struct Trust {
    pub keys: BTreeMap<String, [u8; 32]>,
    pub revoked: BTreeSet<String>,
    pub channel: String,
}
#[derive(Default, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Policy {
    pub automatic: bool,
    pub paused: bool,
    pub package_managed: bool,
    pub pin: Option<String>,
    /// UTC minutes since midnight, half-open; a wrap spans midnight.
    pub window: Option<(u16, u16)>,
}
impl Policy {
    pub fn permits(&self, version: &str, utc: u64, manual: bool) -> bool {
        if self.paused
            || self.package_managed
            || self.pin.as_ref().is_some_and(|pin| pin != version)
        {
            return false;
        }
        if manual {
            return true;
        }
        let minute = ((utc / 60) % 1440) as u16;
        self.automatic
            && match self.window {
                None => true,
                Some((a, b)) if a < 1440 && b < 1440 && a != b => {
                    if a < b {
                        a <= minute && minute < b
                    } else {
                        a <= minute || minute < b
                    }
                }
                _ => false,
            }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub key: String,
    pub payload: String,
    pub signature: Vec<u8>,
}
impl Trust {
    fn verify(&self, signed: &Envelope, fresh: bool) -> Result<Release> {
        ensure!(
            signed.payload.len() <= 4096
                && signed.signature.len() == 64
                && !self.revoked.contains(&signed.key),
            "untrusted release"
        );
        let key = self.keys.get(&signed.key).context("unknown signer")?;
        UnparsedPublicKey::new(&ED25519, key)
            .verify(signed.payload.as_bytes(), &signed.signature)
            .map_err(|_| anyhow::anyhow!("invalid release signature"))?;
        let r: Release = serde_json::from_value(decode_bounded_json(signed.payload.as_bytes())?)?;
        ensure!(
            r.product == "service-lasso-core-api"
                && r.repository == "service-lasso/service-lasso"
                && r.channel == self.channel
                && !self.channel.is_empty(),
            "wrong product or channel"
        );
        ensure!(
            hex(&r.source_commit, 40)
                && hex(&r.sha256, 64)
                && r.sequence > 0
                && r.size > 0
                && r.size <= MAX,
            "invalid provenance or artifact"
        );
        ensure!(
            r.version.len() <= 96
                && r.version.starts_with(|c: char| c.is_ascii_digit())
                && r.version
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c)),
            "invalid release version"
        );
        ensure!(
            r.host == host() && r.protocol == 1 && r.state_schema == 1,
            "incompatible host or schema"
        );
        ensure!(
            r.url
                == format!(
                    "https://github.com/{}/releases/download/{}/lasso-api-{}{}",
                    r.repository,
                    r.version,
                    r.host,
                    std::env::consts::EXE_SUFFIX
                ),
            "invalid source authority"
        );
        if fresh {
            let time = now()?;
            ensure!(
                r.issued <= time && time < r.expires && r.expires - r.issued <= 7 * 86400,
                "stale release metadata"
            );
        }
        Ok(r)
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    highest: u64,
    seen: String,
    active: Option<Envelope>,
    previous: Option<Envelope>,
    trial: Option<Envelope>,
    quarantine: BTreeSet<String>,
    #[serde(default)]
    probation_until: u64,
    #[serde(default)]
    failures: u8,
}
pub trait Supervisor {
    /// Fence writes, terminate and reap any active policy worker before acknowledging.
    fn drain(&mut self) -> Result<()>;
    /// Replace only the policy process, preserving the service owner.
    fn launch(&mut self, verified_path: &Path) -> Result<()>;
    /// Confirm authenticated readiness and stability during the trial.
    fn validate(&mut self, release: &Release) -> Result<()>;
}
pub struct Updater {
    workspace: Workspace,
    base: PathBuf,
    trust: Trust,
    revision: u64,
    journal: Journal,
    blocked: bool,
}
impl Updater {
    pub fn open(root: &Path, trust: Trust) -> Result<Self> {
        let workspace = Workspace::open(root)?;
        let revision = workspace.generation()?;
        let journal = match workspace.read(KEY)? {
            Some(v) => serde_json::from_value(v)?,
            None => Journal::default(),
        };
        let base = root.join(".service-lasso/native-state/versions");
        if !base.try_exists()? {
            fs::create_dir(&base)?
        }
        ensure!(
            fs::symlink_metadata(&base)?.is_dir(),
            "redirected release store"
        );
        Ok(Self {
            workspace,
            base,
            trust,
            revision,
            journal,
            blocked: false,
        })
    }
    fn persist(&mut self) -> Result<()> {
        ensure!(!self.blocked, "reopen update store");
        self.blocked = true;
        self.revision = self.workspace.commit(
            self.revision,
            vec![Change::put(KEY, serde_json::to_value(&self.journal)?)],
        )?;
        self.blocked = false;
        Ok(())
    }
    fn path(&self, r: &Release) -> PathBuf {
        self.base
            .join(format!("{}{}", r.sha256, std::env::consts::EXE_SUFFIX))
    }
    fn verified(&self, r: &Release) -> Result<PathBuf> {
        let p = self.path(r);
        let m = fs::symlink_metadata(&p)?;
        ensure!(
            m.is_file() && m.len() == r.size,
            "missing or changed binary"
        );
        let mut h = Sha256::new();
        let size = std::io::copy(&mut fs::File::open(&p)?.take(r.size + 1), &mut h)?;
        ensure!(
            size == r.size && format!("{:x}", h.finalize()) == r.sha256,
            "binary digest mismatch"
        );
        Ok(p)
    }
    pub fn inspect(&self, e: &Envelope) -> Result<Release> {
        ensure!(
            !self.blocked && self.journal.trial.is_none(),
            "recovery required"
        );
        let r = self.trust.verify(e, true)?;
        ensure!(
            !self.journal.quarantine.contains(&r.sha256),
            "quarantined release"
        );
        ensure!(
            r.sequence > self.journal.highest
                || (r.sequence == self.journal.highest
                    && self.journal.seen == digest(e.payload.as_bytes())),
            "rollback or conflicting sequence"
        );
        Ok(r)
    }
    /// Record a verified observation even when policy defers acquisition.
    pub fn observe(&mut self, e: &Envelope) -> Result<Release> {
        let r = self.inspect(e)?;
        if r.sequence > self.journal.highest {
            self.journal.highest = r.sequence;
            self.journal.seen = digest(e.payload.as_bytes());
            self.persist()?;
        }
        Ok(r)
    }
    pub fn stage(&mut self, e: &Envelope, source: impl Read) -> Result<PathBuf> {
        let r = self.observe(e)?;
        self.clear_stage()?;
        if self.path(&r).try_exists()? {
            return self.verified(&r);
        }
        self.reserve_version(&r)?;
        let mut file = self.begin_stage()?;
        let size = std::io::copy(&mut source.take(r.size + 1), file.as_file_mut())?;
        ensure!(size == r.size, "incomplete or oversized download");
        file.flush()?;
        let mut hash = Sha256::new();
        std::io::copy(&mut file.reopen()?, &mut hash)?;
        ensure!(
            format!("{:x}", hash.finalize()) == r.sha256,
            "download digest mismatch"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.as_file()
                .set_permissions(fs::Permissions::from_mode(0o500))?
        }
        file.as_file().sync_all()?;
        // The final digest must be in custody even if the host exits
        // directly after the no-clobber publication.
        self.remember(&r)?;
        if let Err(error) = file.persist_noclobber(self.path(&r)) {
            self.disown(&r)?;
            return Err(error.error.into());
        }
        #[cfg(unix)]
        fs::File::open(&self.base)?.sync_all()?;
        self.clear_stage()?;
        self.verified(&r)
    }
    pub fn download(&mut self, e: &Envelope) -> Result<PathBuf> {
        let r = self.observe(e)?;
        let client = reqwest::blocking::Client::builder()
            .https_only(true)
            .timeout(Duration::from_secs(120))
            .redirect(reqwest::redirect::Policy::limited(4))
            .build()?;
        let response = client.get(&r.url).send()?.error_for_status()?;
        self.stage(e, response)
    }
    pub fn active(&self) -> Result<Option<PathBuf>> {
        ensure!(
            !self.blocked && self.journal.trial.is_none(),
            "reconcile interrupted trial first"
        );
        self.journal
            .active
            .as_ref()
            .map(|e| self.verified(&self.trust.verify(e, false)?))
            .transpose()
    }
    pub fn activate(
        &mut self,
        e: &Envelope,
        p: &Policy,
        manual: bool,
        s: &mut impl Supervisor,
    ) -> Result<bool> {
        let r = self.inspect(e)?;
        if !p.permits(&r.version, now()?, manual) {
            return Ok(false);
        }
        ensure!(r.sequence == self.journal.highest, "release not staged");
        if let Some(current) = &self.journal.active {
            let previous = self.trust.verify(current, false)?;
            self.verified(&previous)?;
            if previous.sha256 == r.sha256 {
                return Ok(false);
            }
        } else {
            ensure!(manual, "initial installation requires explicit selection")
        }
        let path = self.verified(&r)?;
        self.journal.trial = Some(e.clone());
        self.persist()?;
        if s.drain()
            .and_then(|_| s.launch(&path))
            .and_then(|_| s.validate(&r))
            .is_err()
        {
            self.recover(s)?;
            bail!("trial rejected, prior release restored")
        }
        self.journal.previous = self.journal.active.replace(e.clone());
        self.journal.probation_until = if !manual && self.journal.previous.is_some() {
            now()?.saturating_add(120)
        } else {
            0
        };
        self.journal.failures = 0;
        self.journal.trial = None;
        self.persist()?;
        Ok(true)
    }
    /// Count distinct unexpected worker exits during the first two minutes
    /// after automatic activation, including across supervisor restarts.
    /// A rollback can select only the previous verified release, and never
    /// reduces the accepted channel sequence floor.
    pub fn worker_exited(&mut self, policy: &Policy, s: &mut impl Supervisor) -> Result<bool> {
        ensure!(
            !self.blocked && self.journal.trial.is_none(),
            "reconcile interrupted trial first"
        );
        let time = now()?;
        if time >= self.journal.probation_until || self.journal.previous.is_none() {
            return Ok(false);
        }
        let previous = self
            .trust
            .verify(self.journal.previous.as_ref().unwrap(), false)?;
        if !policy.permits(&previous.version, time, false) {
            return Ok(false);
        }
        self.journal.failures = self.journal.failures.saturating_add(1);
        if self.journal.failures < 3 {
            self.persist()?;
            return Ok(false);
        }
        // Record the rollback decision before attempting to open the old
        // binary. Recovery must remain pending if that file is unavailable.
        ensure!(
            self.journal.active.is_some() && !self.journal.quarantine.contains(&previous.sha256),
            "no verified rollback"
        );
        self.journal.trial = self.journal.active.take();
        self.journal.active = self.journal.previous.take();
        self.journal.probation_until = 0;
        self.persist()?;
        self.recover(s)?;
        Ok(true)
    }
    pub fn recover(&mut self, s: &mut impl Supervisor) -> Result<()> {
        ensure!(!self.blocked, "reopen update store");
        let Some(trial) = self.journal.trial.as_ref() else {
            return Ok(());
        };
        // A revoked candidate must still be removable. Never use its
        // payload as a launch authority during offline restoration.
        let candidate: Release =
            serde_json::from_value(decode_bounded_json(trial.payload.as_bytes())?)?;
        ensure!(hex(&candidate.sha256, 64), "invalid trial identity");
        s.drain()?;
        if let Some(old) = &self.journal.active {
            let previous = self.trust.verify(old, false)?;
            let path = self.verified(&previous)?;
            s.launch(&path)?;
            s.validate(&previous)?;
        }
        self.journal.quarantine.insert(candidate.sha256);
        self.journal.trial = None;
        self.persist()
    }
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Current,
    Available(String),
    Activated(String),
}
impl Updater {
    /// Process one signed channel observation. The host schedules polling
    /// independently from service health and serializes only activation.
    pub fn apply_offer(
        &mut self,
        offer: &Envelope,
        policy: &Policy,
        source: impl FnOnce(&Release) -> Result<Box<dyn Read>>,
        host: &mut impl Supervisor,
    ) -> Result<Outcome> {
        let r = self.observe(offer)?;
        if let Some(old) = &self.journal.active {
            let active = self.trust.verify(old, false)?;
            self.verified(&active)?;
            if active.sha256 == r.sha256 {
                return Ok(Outcome::Current);
            }
        } else {
            bail!("select a signed baseline before automatic updates")
        }
        if !policy.permits(&r.version, now()?, false) {
            return Ok(Outcome::Available(r.version));
        }
        self.clear_stage()?;
        if self.path(&r).try_exists()? {
            self.stage(offer, std::io::empty())?;
        } else {
            self.stage(offer, source(&r)?)?;
        }
        if self.activate(offer, policy, false, host)? {
            Ok(Outcome::Activated(r.version))
        } else {
            Ok(Outcome::Available(r.version))
        }
    }
}
