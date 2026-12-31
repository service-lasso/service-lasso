//! Only local owner configuration can opt into the signed native channel.
use super::{Engine, Query, Role};
use lasso_native::runtime::Runtime;

// Stdout is reserved for protocol frames when the owner is an MCP client.
macro_rules! channel_event {
    ($($arg:tt)*) => {
        if !super::stdio::enabled() { println!($($arg)*); }
    };
}
use anyhow::{Context, Result, ensure};
use lasso_updater::{Envelope, Policy, Release, Supervisor, Trust, Updater};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Enrollment {
    root: PathBuf,
    keys: BTreeMap<String, [u8; 32]>,
    revoked: BTreeSet<String>,
    channel: String,
}
fn read<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T> {
    let meta = fs::symlink_metadata(p)?;
    ensure!(
        meta.is_file() && meta.len() <= 16384,
        "invalid control file"
    );
    let mut data = Vec::new();
    fs::File::open(p)?.take(16385).read_to_end(&mut data)?;
    ensure!(data.len() <= 16384, "control size");
    Ok(serde_json::from_value(lasso_state::decode_bounded_json(
        &data,
    )?)?)
}
struct Trial<'a> {
    prior: Option<&'a mut Engine>,
    engine: &'a mut Option<Engine>,
    epoch: &'a mut u64,
    runtime: &'a mut Runtime,
    locator: Option<&'a lasso_state::NativeInstance>,
}
impl Supervisor for Trial<'_> {
    fn drain(&mut self) -> Result<()> {
        if let Some(prior) = self.prior.as_mut() {
            if prior.child.try_wait()?.is_none() {
                prior.child.kill()?;
            }
            prior.child.wait()?;
            self.prior = None;
        }
        if let Some(mut engine) = self.engine.take() {
            if engine.child.try_wait()?.is_none() {
                engine.child.kill()?;
            }
            engine.child.wait()?;
        }
        Ok(())
    }
    fn launch(&mut self, verified_path: &Path) -> Result<()> {
        *self.epoch = self.epoch.checked_add(1).context("worker epoch")?;
        *self.engine = Some(Engine::launch(
            verified_path,
            *self.epoch,
            self.runtime,
            self.locator,
        )?);
        Ok(())
    }
    fn validate(&mut self, _: &Release) -> Result<()> {
        let engine = self.engine.as_mut().context("missing trial")?;
        for round in 0..3 {
            let mut challenge = [0; 16];
            getrandom::fill(&mut challenge).map_err(|_| anyhow::anyhow!("entropy"))?;
            let q = Query {
                epoch: engine.epoch,
                revision: 0,
                request_id: format!("{:032x}", u128::from_be_bytes(challenge)),
                role: Role::Anonymous,
                method: "GET".into(),
                target: "/api/health".into(),
                body: Value::Null,
                services: Vec::new(),
                digest: String::new(),
                binding: String::new(),
                audit: vec![],
            };
            let d = engine.decide(&q)?;
            ensure!(
                d.status == 200
                    && d.result["service"] == "service-lasso"
                    && d.result["status"] == "ok"
                    && d.result["api"]["status"] == "up",
                "trial health failed"
            );
            if round < 2 {
                thread::sleep(Duration::from_millis(250))
            }
        }
        Ok(())
    }
}
type Pending = thread::JoinHandle<(Updater, Result<Envelope>)>;
pub(super) struct Channel {
    root: PathBuf,
    store: Option<Updater>,
    pending: Option<Pending>,
    next: Instant,
    seen: String,
    reported_exit: Option<u64>,
}
impl Channel {
    pub fn open(
        config: &Path,
        workspace: &Path,
        services: &Path,
        baseline: &Path,
        runtime: &mut Runtime,
        locator: Option<&lasso_state::NativeInstance>,
    ) -> Result<(Self, Engine, PathBuf)> {
        let e: Enrollment = read(config)?;
        ensure!(e.root.is_absolute(), "absolute update root required");
        let root = e.root.canonicalize()?;
        for other in [workspace.canonicalize()?, services.canonicalize()?] {
            ensure!(
                !root.starts_with(&other) && !other.starts_with(&root),
                "update root overlaps service authority"
            )
        }
        let mut store = Updater::open(
            &e.root,
            Trust {
                keys: e.keys,
                revoked: e.revoked,
                channel: e.channel,
            },
        )?;
        let mut engine = None;
        let mut epoch = 0;
        let mut trial = Trial {
            prior: None,
            engine: &mut engine,
            epoch: &mut epoch,
            runtime,
            locator,
        };
        store.recover(&mut trial)?;
        if store.active()?.is_none() {
            let signed = read(&root.join("baseline.json"))?;
            store.stage(&signed, fs::File::open(baseline)?)?;
            ensure!(
                store.activate(&signed, &Policy::default(), true, &mut trial)?,
                "baseline refused"
            );
        }
        let path = store.active()?.context("signed baseline required")?;
        if engine.is_none() {
            engine = Some(Engine::launch(&path, 1, runtime, locator)?)
        }
        Ok((
            Self {
                root,
                store: Some(store),
                pending: None,
                next: Instant::now(),
                seen: String::new(),
                reported_exit: None,
            },
            engine.unwrap(),
            path,
        ))
    }
    /// Never restart from a cached pathname. The store checks the signed
    /// active record and the actual file, including during offline recovery.
    pub fn admits_restart(&self, path: &Path) -> bool {
        self.store
            .as_ref()
            .is_some_and(|s| matches!(s.active(),Ok(Some(p)) if p==path))
    }
    pub fn tick(
        &mut self,
        engine: &mut Engine,
        path: &mut PathBuf,
        epoch: &mut u64,
        runtime: &mut Runtime,
        locator: Option<&lasso_state::NativeInstance>,
    ) -> Result<()> {
        if self.pending.as_ref().is_some_and(|t| t.is_finished()) {
            let (mut store, result) = self
                .pending
                .take()
                .unwrap()
                .join()
                .map_err(|_| anyhow::anyhow!("stager failed"))?;
            if let Ok(offer) = result {
                let policy = read::<Policy>(&self.root.join("policy.json")).unwrap_or_default();
                let unchanged =
                    read::<Envelope>(&self.root.join("offer.json")).is_ok_and(|latest| {
                        latest.payload == offer.payload
                            && latest.signature == offer.signature
                            && latest.key == offer.key
                    });
                if unchanged {
                    let mut active = None;
                    let outcome = store.activate(
                        &offer,
                        &policy,
                        false,
                        &mut Trial {
                            prior: Some(engine),
                            engine: &mut active,
                            epoch,
                            runtime,
                            locator,
                        },
                    );
                    *path = store.active()?.context("no verified offline release")?;
                    if let Some(selected) = active {
                        *engine = selected
                    }
                    let event = match outcome {
                        Ok(true) => "activated",
                        Ok(false) => "deferred",
                        Err(_) => "rolled_back",
                    };
                    channel_event!(
                        "{}",
                        json!({"event":event,"epoch":epoch,"pid":engine.child.id()})
                    );
                }
            } else {
                channel_event!("{}", json!({"event":"staging_failed"}));
            }
            self.store = Some(store);
        }
        // The actor observes an exited child repeatedly while waiting for
        // a retry. Count each authorized epoch once, even after slow staging.
        if self.pending.is_none()
            && engine.child.try_wait()?.is_some()
            && self.reported_exit != Some(engine.epoch)
        {
            self.reported_exit = Some(engine.epoch);
            let store = self.store.as_mut().context("missing installation owner")?;
            let policy = read::<Policy>(&self.root.join("policy.json")).unwrap_or_default();
            let mut active = None;
            if store.worker_exited(
                &policy,
                &mut Trial {
                    prior: Some(engine),
                    engine: &mut active,
                    epoch,
                    runtime,
                    locator,
                },
            )? {
                *path = store.active()?.context("offline recovery failed")?;
                *engine = active.context("restored worker missing")?;
                channel_event!(
                    "{}",
                    json!({"event":"rolled_back","epoch":epoch,"pid":engine.child.id()})
                );
                return Ok(());
            }
        }
        if self.pending.is_some() || Instant::now() < self.next {
            return Ok(());
        }
        self.next = Instant::now() + Duration::from_secs(3);
        let Ok(offer) = read::<Envelope>(&self.root.join("offer.json")) else {
            return Ok(());
        };
        let policy = read::<Policy>(&self.root.join("policy.json")).unwrap_or_default();
        let store = self.store.as_mut().context("missing install lease")?;
        let Ok(r) = store.observe(&offer) else {
            return Ok(());
        };
        if path.file_stem().is_some_and(|v| v == r.sha256.as_str()) {
            return Ok(());
        }
        if self.seen != r.sha256 {
            channel_event!("{}", json!({"event":"available","version":r.version}));
            self.seen = r.sha256.clone();
        }
        if !policy.permits(
            &r.version,
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
            false,
        ) {
            return Ok(());
        }
        let mut store = self.store.take().unwrap();
        let local = self.root.join(format!("{}.download", r.sha256));
        self.pending = Some(thread::spawn(move || {
            let result = (|| -> Result<Envelope> {
                if let Ok(m) = fs::symlink_metadata(&local) {
                    ensure!(m.is_file(), "redirected artifact");
                    store.stage(&offer, fs::File::open(local)?)?;
                } else {
                    store.download(&offer)?;
                }
                Ok(offer)
            })();
            (store, result)
        }));
        Ok(())
    }
}
