//! Fixed generated acceptance child only; never normal Runtime admission.
use super::*;
use std::{
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    sync::Mutex,
    sync::atomic::{AtomicBool, Ordering},
};
static ACTIVE: AtomicBool = AtomicBool::new(false);
static UNCERTAIN: Mutex<Option<Retained>> = Mutex::new(None);
const CHILD: &str = "runtime::generated_config::ledger::exchange::trial::tests::fixed_health_child";
const MARKER: &[u8] = b"generated-health-fixture-v1\n";
const HEALTH: &str = "http://127.0.0.1:${endpoint.web.port}/health";
struct Image {
    path: PathBuf,
    file: fs::File,
    stamp: (u64, u64, u64, i64, i64, i64, i64),
    digest: String,
}
impl Image {
    fn stamp(m: &fs::Metadata) -> Result<(u64, u64, u64, i64, i64, i64, i64)> {
        ensure!(
            m.is_file() && m.len() <= 64 * 1024 * 1024,
            "fixed trial image refused"
        );
        Ok((
            m.dev(),
            m.ino(),
            m.len(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
        ))
    }
    fn open(path: PathBuf) -> Result<Self> {
        ensure!(path.is_absolute(), "absolute fixed image required");
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)?;
        let mut image = Self {
            stamp: Self::stamp(&file.metadata()?)?,
            path,
            file,
            digest: String::new(),
        };
        image.digest = image.bytes()?;
        image.verify()?;
        Ok(image)
    }
    fn bytes(&mut self) -> Result<String> {
        self.file.seek(SeekFrom::Start(0))?;
        let mut bytes = Vec::new();
        std::io::Read::by_ref(&mut self.file)
            .take(64 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 == self.stamp.2,
            "fixed image length changed"
        );
        Ok(hash(&bytes))
    }
    fn verify(&mut self) -> Result<()> {
        ensure!(
            Self::stamp(&fs::symlink_metadata(&self.path)?)? == self.stamp
                && Self::stamp(&self.file.metadata()?)? == self.stamp,
            "fixed trial image changed"
        );
        ensure!(
            self.bytes()? == self.digest && Self::stamp(&self.file.metadata()?)? == self.stamp,
            "fixed trial image changed"
        );
        Ok(())
    }
}
struct Retained {
    _owner: Option<writer::Committed>,
    _candidate: Option<(stage::Stage, Intent)>,
    _selection: Option<selected::Selected>,
    _process: Option<OwnedService>,
    _images: Vec<Image>,
    _root: Option<fs::File>,
    _events: Option<fs::File>,
}
pub(in crate::runtime::generated_config) struct Trial {
    owner: Option<writer::Committed>,
    candidate: Option<(stage::Stage, Intent)>,
    selected: Option<selected::Selected>,
    process: Option<OwnedService>,
    images: Vec<Image>,
    root: Option<fs::File>,
    events: Option<fs::File>,
    used: bool,
    effect_started: bool,
    stopped: bool,
    permit: bool,
}
impl Drop for Trial {
    fn drop(&mut self) {
        if self.effect_started && !self.stopped {
            // Preserve the native lease and every original process capability still
            // available. A constructor error provides no new custody/drain proof.
            let retained = Retained {
                _owner: self.owner.take(),
                _candidate: self.candidate.take(),
                _selection: self.selected.take(),
                _process: self.process.take(),
                _images: std::mem::take(&mut self.images),
                _root: self.root.take(),
                _events: self.events.take(),
            };
            let mut slot = UNCERTAIN.lock().unwrap_or_else(|p| p.into_inner());
            if slot.is_none() {
                *slot = Some(retained);
            } else {
                std::mem::forget(retained);
            }
            eprintln!("Generated health trial uncertain; original native lease retained");
        } else if self.permit {
            ACTIVE.store(false, Ordering::Release);
        }
    }
}
impl Trial {
    pub(in crate::runtime::generated_config) fn fresh(
        mut owner: writer::Committed,
    ) -> Result<Self> {
        ensure!(!owner.trial_used, "fixed fresh trial already consumed");
        owner.verify()?;
        let manifest = owner.runtime.inventory.services[&owner.record.claim.service].clone();
        let selected =
            selected::Selected::reserve(&manifest, &owner.parent.join(&owner.record.target))?;
        ensure!(
            Some(selected.addresses()) == owner.record.selection.as_deref(),
            "fixed trial selection changed"
        );
        owner.trial_used = true;
        Self::new(owner, None, selected)
    }
    pub(in crate::runtime::generated_config) fn reconciled(mut prepared: Prepared) -> Result<Self> {
        prepared.verify()?;
        ensure!(
            prepared.intent.phase == "committed",
            "durable current receipt required for fixed trial"
        );
        Self::new(
            prepared.owner,
            Some((prepared.stage, prepared.intent)),
            prepared.selected,
        )
    }
    fn new(
        owner: writer::Committed,
        candidate: Option<(stage::Stage, Intent)>,
        selected: selected::Selected,
    ) -> Result<Self> {
        let program = std::env::current_exe()?;
        let companion = companion(&program)?;
        ensure!(
            owner.runtime.custodian == companion,
            "fixed trial custodian mismatch"
        );
        let root = owner
            .runtime
            .workspace_root()
            .parent()
            .context("fixed root missing")?;
        let root_handle = stage::absolute(root)?;
        let events = stage::absolute(&root.join("fixed-health-events"))?;
        let marker = Image::open(root.join("generated-health-fixture"))?;
        ensure!(
            marker.digest == hash(MARKER),
            "fixed marker contents refused"
        );
        let mut trial = Self {
            images: vec![Image::open(program)?, Image::open(companion)?, marker],
            root: Some(root_handle),
            events: Some(events),
            owner: Some(owner),
            candidate,
            selected: Some(selected),
            process: None,
            used: false,
            effect_started: false,
            stopped: false,
            permit: false,
        };
        trial.verify()?;
        Ok(trial)
    }
    fn expiry(&self) -> Result<()> {
        let owner = self.owner.as_ref().context("fixed owner missing")?;
        ensure!(
            owner.record.claim.current()
                && self
                    .candidate
                    .as_ref()
                    .is_none_or(|(_, i)| i.claim.current()),
            "fixed trial claim expired"
        );
        Ok(())
    }
    fn verify(&mut self) -> Result<()> {
        let owner = self.owner.as_mut().context("fixed owner missing")?;
        ensure!(
            owner.runtime.blocked
                && owner.runtime.live.is_empty()
                && owner.runtime.retry.is_empty()
                && owner.runtime.failed_launches.is_empty(),
            "normal Runtime guard changed"
        );
        let root = owner
            .runtime
            .workspace_root()
            .parent()
            .context("fixed root missing")?;
        let held = self.root.as_ref().context("original fixed root missing")?;
        ensure!(
            stage::Identity::held(held)? == stage::Identity::held(&stage::absolute(root)?)?,
            "fixed root replaced"
        );
        let metadata = self.images[2].file.metadata()?;
        ensure!(
            metadata.is_file()
                && metadata.nlink() == 1
                && metadata.uid() == unsafe { libc::geteuid() }
                && metadata.mode() & 0o7777 == 0o600
                && self.images[2].digest == hash(MARKER),
            "fixed generated trial marker refused"
        );
        ensure!(
            held.metadata()?.uid() == unsafe { libc::geteuid() }
                && held.metadata()?.mode() & 0o7777 == 0o700,
            "private fixed trial root required"
        );
        let events = self
            .events
            .as_ref()
            .context("original fixed event directory missing")?;
        let current = stage::absolute(&root.join("fixed-health-events"))?;
        ensure!(
            stage::Identity::held(events)? == stage::Identity::held(&current)?
                && events.metadata()?.uid() == unsafe { libc::geteuid() }
                && events.metadata()?.mode() & 0o7777 == 0o700,
            "fixed event directory replaced or untrusted"
        );
        let generation = owner.runtime.workspace.generation()?;
        let manifest = if let Some((stage, intent)) = &mut self.candidate {
            ensure!(
                intent.accepted_generation == Some(generation),
                "fixed trial generation changed"
            );
            linked(&owner.runtime.workspace, &owner.record, intent)?;
            ensure!(
                intent.phase == "committed",
                "uncommitted fixed trial receipt"
            );
            let manifest = source(&owner.runtime.workspace, &intent.claim, true)?;
            names(&owner.parent, &owner.record, intent)?;
            render(&manifest, &owner.parent, &owner.record, intent)?;
            let (current, backup) = intent.frames(&owner.record)?;
            current.same_stage(&mut owner.stage, &owner.parent)?;
            backup.same_stage(stage, &owner.parent)?;
            manifest
        } else {
            ensure!(
                owner.record.accepted_generation == Some(generation),
                "fixed trial generation changed"
            );
            owner.verify()?;
            owner.runtime.inventory.services[&owner.record.claim.service].clone()
        };
        ensure!(
            owner.record.claim.service == "demo"
                && manifest["healthchecks"]
                    == json!([{"type":"http","url":HEALTH,"timeout":400,"interval":20,"retries":5}])
                && manifest["config"]
                    == json!({"files":[{"path":"settings/root","content":"${SERVICE_ROOT}"},{"path":"settings/port","content":"${endpoint.web.port}"}]}),
            "fixed health declaration required"
        );
        if let Some(selected) = &self.selected {
            selected.verify(&manifest, &owner.parent.join(&owner.record.target))?;
        }
        for image in &mut self.images {
            image.verify()?;
        }
        self.expiry()
    }
    fn normal_refused(&mut self) -> Result<()> {
        let owner = self.owner.as_mut().context("fixed owner missing")?;
        let before = owner.runtime.workspace.snapshot()?;
        ensure!(
            owner.runtime.operations().is_err()
                && owner
                    .runtime
                    .persist("fixed_trial_must_refuse", None)
                    .is_err(),
            "normal guard did not refuse"
        );
        let request = serde_json::from_value(
            json!({"action":"start","serviceId":"demo","generation":owner.runtime.revision()}),
        )?;
        ensure!(
            owner.runtime.dispatch(request).is_err()
                && owner.runtime.blocked
                && owner.runtime.workspace.snapshot()? == before,
            "normal mutation guard changed"
        );
        Ok(())
    }
    pub(in crate::runtime::generated_config) fn run(
        mut self,
        mut authorize: impl FnMut() -> Result<()>,
    ) -> Result<Self> {
        ensure!(!self.used, "fixed trial entry consumed");
        self.used = true;
        self.verify()?;
        self.normal_refused()?;
        ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| anyhow::anyhow!("another fixed trial is active or uncertain"))?;
        self.permit = true;
        let config = self
            .selected
            .as_ref()
            .context("fixed selection missing")?
            .config();
        let owner = self.owner.as_ref().context("fixed owner missing")?;
        let cwd = owner.parent.join(&owner.record.target);
        let root = owner
            .runtime
            .workspace_root()
            .parent()
            .context("fixed root missing")?
            .to_owned();
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce)?;
        let nonce = nonce.iter().map(|b| format!("{b:02x}")).collect::<String>();
        ensure!(
            config.ports.len() == 1,
            "one fixed health endpoint required"
        );
        let address = config.ports[0];
        let mut env = BTreeMap::from([
            ("PATH".into(), String::new()),
            ("SL2515_FIXED_HEALTH".into(), nonce.clone()),
            (
                "SL2515_FIXED_ROOT".into(),
                root.to_string_lossy().into_owned(),
            ),
        ]);
        let event_metadata = self
            .events
            .as_ref()
            .context("fixed event directory missing")?
            .metadata()?;
        env.insert(
            "SL2515_FIXED_EVENTS_ID".into(),
            format!("{}:{}", event_metadata.dev(), event_metadata.ino()),
        );
        // No manifest environment or command body reaches this fixed acceptance child.
        env.insert("RUST_BACKTRACE".into(), "0".into());
        let spec = LaunchSpec {
            program: self.images[0].path.clone(),
            args: vec![
                "--exact".into(),
                CHILD.into(),
                "--ignored".into(),
                "--nocapture".into(),
                "--test-threads=1".into(),
            ],
            cwd,
            env,
            ports: vec![address],
            health: None,
            log_capacity: 4096,
            startup_timeout_ms: 5000,
            lease_path: Some(root.join("fixed-health-custody.lock")),
        };
        authorize()?;
        self.verify()?;
        self.expiry()?;
        // Release only after the final source, physical, actor and expiry fences.
        // The fixed child must bind this exact address; collision cannot reselect.
        let config = self
            .selected
            .take()
            .context("fixed selection missing")?
            .into_config();
        self.effect_started = true;
        self.process = Some(OwnedService::start(&self.images[1].path, spec)?);
        let pid = self
            .process
            .as_mut()
            .context("fixed child missing")?
            .status()?
            .pid;
        let body = format!("SL2515:{nonce}:{}", address.port());
        let expected = response(body.as_bytes());
        let health = lasso_process::TcpHealth { address, expected };
        let result = (|| -> Result<()> {
            let until = Instant::now() + Duration::from_secs(2);
            loop {
                let current = self
                    .process
                    .as_mut()
                    .context("fixed child missing")?
                    .status()?;
                ensure!(
                    current.pid == pid && current.running,
                    "fixed child exited before health"
                );
                if lasso_process::probe(&health, Duration::from_millis(50)).is_ok() {
                    break;
                }
                ensure!(Instant::now() < until, "fixed health witness deadline");
                thread::sleep(Duration::from_millis(10));
            }
            config.wait_owned(&mut Default::default(), || {
                let current = self
                    .process
                    .as_mut()
                    .context("fixed child missing")?
                    .status()?;
                Ok(current.pid == pid && current.running)
            })?;
            lasso_process::probe(&health, Duration::from_millis(200))?;
            self.verify()?;
            Ok(())
        })();
        let final_state = self
            .process
            .as_mut()
            .context("fixed child missing")?
            .stop_snapshot()?;
        ensure!(
            final_state.pid == pid && !final_state.running,
            "fixed child stop unconfirmed"
        );
        self.process.take();
        self.stopped = true;
        self.normal_refused()?;
        self.verify()?;
        ensure!(
            std::net::TcpListener::bind(address).is_ok(),
            "fixed endpoint not released"
        );
        result?;
        Ok(self)
    }
    pub(in crate::runtime::generated_config) fn fresh_owner(mut self) -> Result<writer::Committed> {
        ensure!(
            self.stopped && self.used && self.candidate.is_none(),
            "stopped fresh trial required"
        );
        self.verify()?;
        self.owner.take().context("fixed owner missing")
    }
}
pub(in crate::runtime::generated_config) fn companion(program: &Path) -> Result<PathBuf> {
    let parent = program
        .parent()
        .context("fixed test artifact directory missing")?;
    let profile = if parent.file_name().is_some_and(|n| n == "out") {
        // Cargo 1.101's per-package compiler artifact layout.
        let package = parent
            .parent()
            .and_then(Path::parent)
            .context("fixed package directory missing")?;
        ensure!(
            package.file_name().is_some_and(|n| n == "lasso-native"),
            "fixed package artifact required"
        );
        let build = package.parent().context("fixed build directory missing")?;
        ensure!(
            build.file_name().is_some_and(|n| n == "build"),
            "fixed build artifact required"
        );
        build.parent().context("fixed profile directory missing")?
    } else {
        ensure!(
            parent.file_name().is_some_and(|n| n == "deps"),
            "fixed test dependency artifact required"
        );
        parent.parent().context("fixed profile directory missing")?
    };
    Ok(profile.join("lasso-process-custodian"))
}
fn response(body: &[u8]) -> Vec<u8> {
    let mut bytes = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    bytes.extend_from_slice(body);
    bytes
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "fixed child of same-owner generated health acceptance only"]
    fn fixed_health_child() {
        let nonce = std::env::var("SL2515_FIXED_HEALTH").unwrap();
        assert!(nonce.len() == 32 && nonce.bytes().all(|b| b.is_ascii_hexdigit()));
        let root = PathBuf::from(std::env::var("SL2515_FIXED_ROOT").unwrap());
        assert!(root.is_absolute());
        assert_eq!(
            Image::open(root.join("generated-health-fixture"))
                .unwrap()
                .digest,
            hash(MARKER)
        );
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(
            fs::read_to_string("settings/root").unwrap(),
            cwd.to_str().unwrap()
        );
        let text = fs::read_to_string("settings/port").unwrap();
        let port: u16 = text.parse().unwrap();
        assert!(port > 0 && text == port.to_string());
        let events = root.join("fixed-health-events");
        let metadata = fs::symlink_metadata(&events).unwrap();
        assert_eq!(
            std::env::var("SL2515_FIXED_EVENTS_ID").unwrap(),
            format!("{}:{}", metadata.dev(), metadata.ino())
        );
        let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        let events = root.join("fixed-health-events");
        let metadata = fs::symlink_metadata(&events).unwrap();
        assert!(
            metadata.is_dir()
                && metadata.uid() == unsafe { libc::geteuid() }
                && metadata.mode() & 0o7777 == 0o700
        );
        let mut event = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(events.join(&nonce))
            .unwrap();
        writeln!(event, "{port}").unwrap();
        event.sync_all().unwrap();
        let bytes = response(format!("SL2515:{nonce}:{port}").as_bytes());
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            stream
                .set_read_timeout(Some(Duration::from_millis(5)))
                .unwrap();
            let mut input = [0u8; 1024];
            let _ = stream.read(&mut input);
            let _ = stream.write_all(&bytes);
        }
    }
}
