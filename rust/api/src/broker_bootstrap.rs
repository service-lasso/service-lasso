//! Linux supervisor bootstrap. The caller owns setup authorization and the lease.
use anyhow::{Result, anyhow, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lasso_broker::{Auth, Client, Options, resolve};
use lasso_catalog::{Catalog, Host, Installer};
use lasso_process::{LaunchSpec, OwnedService};
use lasso_state::{BrokerSetupState, Workspace};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
#[derive(PartialEq, Eq)]
struct Socket {
    path: PathBuf,
    dev: u64,
    ino: u64,
}
impl Socket {
    fn observe(path: &Path) -> Result<Self> {
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.file_type().is_socket() && meta.uid() == unsafe { libc::geteuid() },
            "foreign Broker endpoint"
        );
        Ok(Self {
            path: path.into(),
            dev: meta.dev(),
            ino: meta.ino(),
        })
    }
    fn remove(self) -> Result<()> {
        match self.path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            other => {
                other?;
            }
        }
        ensure!(
            Self::observe(&self.path)? == self,
            "Broker endpoint changed"
        );
        std::fs::remove_file(self.path)?;
        Ok(())
    }
}
pub struct Peer {
    program: PathBuf,
    signing: Option<String>,
    socket: Option<Socket>,
    child: OwnedService,
    target: String,
    token: String,
}
impl Peer {
    pub fn take_connector(
        &mut self,
    ) -> Result<lasso_native::runtime::broker_consumer::BrokerConnector> {
        let status = self.child.status()?;
        ensure!(status.running, "Broker unavailable");
        lasso_native::runtime::broker_consumer::BrokerConnector::new(
            self.target.clone(),
            self.token.clone(),
            self.program.clone(),
            EXECUTABLE.into(),
            self.signing
                .take()
                .ok_or_else(|| anyhow!("already attached"))?,
            lasso_broker::TransportBinding {
                kind: "unix-uid".into(),
                subject: unsafe { libc::geteuid() }.to_string(),
            },
        )?
        .require_peer(status.pid)
    }
    pub fn supervisor_probe(&mut self) -> Result<lasso_native::runtime::BrokerProbe> {
        let pid = self.child.status()?.pid;
        Ok(lasso_native::runtime::BrokerProbe {
            target: self.target.clone(),
            token: self.token.clone(),
            status: Box::new(move |target, token| {
                tokio::runtime::Handle::current().block_on(ready(target, token, pid))
            }),
        })
    }

    pub async fn operator_client(&mut self, w: &Workspace) -> Result<Client> {
        self.check(w).await?;
        let status = self.child.status()?;
        ensure!(status.running);
        let socket = self
            .target
            .strip_prefix("unix:")
            .ok_or_else(|| anyhow!("transport"))?;
        let target = resolve(Options {
            socket: Some(socket),
            ..Default::default()
        })
        .map_err(|_| anyhow!("transport"))?;
        Client::new(
            target,
            Auth::TokenHeader,
            &self.token,
            Duration::from_secs(3),
        )
        .and_then(|c| c.require_unix_pid(status.pid))
        .map_err(|_| anyhow!("private operator client"))
    }
    pub async fn check(&mut self, w: &Workspace) -> Result<()> {
        let status = self.child.status()?;
        ensure!(status.running, "Broker unavailable");
        w.verify_broker_runtime_probe(&self.target, &self.token)?;
        ready(&self.target, &self.token, status.pid).await
    }
    pub fn stop(mut self) -> Result<()> {
        self.shutdown()
    }
    fn shutdown(&mut self) -> Result<()> {
        self.child.stop()?;
        if let Some(socket) = self.socket.take() {
            socket.remove()?;
        }
        Ok(())
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
async fn ready(target: &str, token: &str, pid: u32) -> Result<()> {
    let options = Options {
        socket: Some(
            target
                .strip_prefix("unix:")
                .ok_or_else(|| anyhow!("private transport required"))?,
        ),
        ..Default::default()
    };
    let target = resolve(options).map_err(|_| anyhow!("private transport unavailable"))?;
    let client = Client::new(target, Auth::TokenHeader, token, Duration::from_secs(2))
        .and_then(|client| client.require_unix_pid(pid))
        .map_err(|_| anyhow!("Broker binding failed"))?;
    let status = client
        .status()
        .await
        .map_err(|_| anyhow!("Broker unavailable"))?;
    ensure!(status.ready && status.key_available, "Broker unavailable");
    Ok(())
}

const EXECUTABLE: &str = "555c23a6f0925e34351e797f414c3a58db67aaa889a4c7462de8b000dcd2bf9a";
fn acquire(catalog: &Path, cache: &Path) -> lasso_catalog::Result<PathBuf> {
    const PIN: &str = "5827a621bca6173d2d578e1acf9a4f074fc836bc5c89e73a15aedbf259124614";
    // Independent executable digest from the pinned archive. A rewritten cache receipt cannot authorize a different peer.

    let catalog = Catalog::load(catalog)?;
    let mut entries = catalog
        .entries
        .iter()
        .filter(|x| x["id"] == "@secretsbroker");
    let mut s = lasso_catalog::resolve(entries.next().ok_or("missing Broker")?, &Host::current())?;
    if entries.next().is_some()
        || s.repo != "service-lasso/lasso-secretsbroker"
        || s.tag != "2026.10.15-3590178"
        || s.asset_name != "secretsbroker-linux.tar.gz"
        || s.asset_url.is_some()
        || s.args != ["serve"]
        || s.command.trim_start_matches("./") != "secretsbroker"
        || s.sha256.as_deref().is_some_and(|v| v != PIN)
    {
        return Err("unsupported Broker release".into());
    }
    s.sha256 = Some(PIN.into());
    let installer = Installer::new(cache)?;
    let cold = installer.acquire(&s, true, false)?;
    let warm = installer.acquire(&s, true, true)?;
    if cold.sha256 != PIN
        || warm.sha256 != PIN
        || !warm.reused
        || cold.files != warm.files
        || warm.files.get("secretsbroker").map(String::as_str) != Some(EXECUTABLE)
        || warm.command.file_name() != Some("secretsbroker".as_ref())
        || !warm
            .command
            .canonicalize()?
            .starts_with(cache.canonicalize()?)
    {
        return Err("Broker acquisition mismatch".into());
    }
    Ok(warm.command)
}
fn secret() -> Result<String> {
    let mut b = [0; 32];
    getrandom::fill(&mut b).map_err(|_| anyhow!("random source unavailable"))?;
    let value = URL_SAFE_NO_PAD.encode(b);
    b.fill(0);
    Ok(value)
}
pub async fn provision(
    w: &mut Workspace,
    catalog: &Path,
    cache: &Path,
    custodian: &Path,
) -> Result<Peer> {
    launch(w, catalog, cache, custodian, None).await
}
/// Only the trusted supervisor supplies this explicit generated workspace root.
pub async fn restart(
    w: &mut Workspace,
    root: &Path,
    catalog: &Path,
    cache: &Path,
    custodian: &Path,
) -> Result<Peer> {
    launch(w, catalog, cache, custodian, Some(root)).await
}
struct Identity {
    token: String,
    signing: String,
    master: String,
    directory: PathBuf,
    socket: PathBuf,
}
fn enrolled(w: &Workspace, root: &Path) -> Result<Identity> {
    use std::io::Read;
    let directory = root.join(".service-lasso/secretsbroker");
    w.verify_enrolled_broker_directory(&directory)?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(directory.join("runtime-credentials.json"))?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file()
            && meta.nlink() == 1
            && meta.mode() & 0o077 == 0
            && meta.uid() == unsafe { libc::geteuid() },
        "private identity required"
    );
    let mut bytes = Vec::new();
    file.take(256 * 1024 + 1).read_to_end(&mut bytes)?;
    w.verify_enrolled_broker_file(&directory, &bytes)?;
    let value = lasso_state::decode_bounded_json(&bytes)?;
    bytes.fill(0);
    let payload = &value["payload"];
    let field = |v: &serde_json::Value| {
        v.as_str()
            .map(String::from)
            .ok_or_else(|| anyhow!("invalid identity"))
    };
    Ok(Identity {
        token: field(&payload["apiToken"])?,
        signing: field(&payload["launchSigningKey"])?,
        master: field(&payload["masterKey"])?,
        directory,
        socket: field(&payload["transport"]["socketPath"])?.into(),
    })
}
async fn launch(
    w: &mut Workspace,
    catalog: &Path,
    cache: &Path,
    custodian: &Path,
    existing: Option<&Path>,
) -> Result<Peer> {
    ensure!(
        cfg!(target_arch = "x86_64")
            && w.broker_setup_state()?
                == if existing.is_some() {
                    BrokerSetupState::Initialized
                } else {
                    BrokerSetupState::Fresh
                },
        "unexpected workspace lifecycle"
    );
    let catalog = catalog.to_owned();
    let cache = cache.to_owned();
    let program = tokio::task::spawn_blocking(move || acquire(&catalog, &cache))
        .await?
        .map_err(anyhow::Error::from_boxed)?;
    let Identity {
        token,
        signing,
        master,
        directory,
        socket,
    } = if let Some(root) = existing {
        enrolled(w, root)?
    } else {
        let (token, signing, master) = (secret()?, secret()?, secret()?);
        let (directory, socket) = w.create_broker_identity(
            &chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            [&token, &signing, &master],
        )?;
        Identity {
            token,
            signing,
            master,
            directory,
            socket,
        }
    };
    ensure!(
        matches!(socket.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
        "Broker endpoint occupied"
    );
    let path = |name: &str| directory.join(name).to_string_lossy().into_owned();
    let env = [
        ("PATH", String::new()),
        ("SECRETSBROKER_MODE", "production".into()),
        ("SECRETSBROKER_STATE", "ready".into()),
        ("SECRETSBROKER_API_TOKEN", token.clone()),
        ("SECRETSBROKER_MASTER_KEY", master),
        ("SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY", signing.clone()),
        ("SECRETSBROKER_STORE_PATH", path("store.json")),
        ("SECRETSBROKER_AUDIT_PATH", path("audit.jsonl")),
        ("SECRETSBROKER_EVENTS_PATH", path("events.jsonl")),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    let mut spec = LaunchSpec {
        program: program.clone(),
        lease_path: None,
        args: vec![
            "key".into(),
            "initialize".into(),
            "--store".into(),
            path("store.json"),
            "--audit".into(),
            path("audit.jsonl"),
        ],
        cwd: directory.clone(),
        env,
        ports: vec![],
        health: None,
        log_capacity: 4096,
        startup_timeout_ms: 5000,
    };
    if existing.is_none() {
        OwnedService::run_task(custodian, spec.clone(), Duration::from_secs(15))
            .map_err(|_| anyhow!("Broker initialization failed"))?;
    }
    let socket = socket
        .to_str()
        .ok_or_else(|| anyhow!("private transport unavailable"))?;
    let target = format!("unix:{socket}");
    let candidate = if existing.is_some() {
        w.verify_broker_runtime_probe(&target, &token)?;
        None
    } else {
        Some(w.broker_enrollment_candidate(&target, &token)?)
    };
    spec.args = [
        "serve",
        "--transport",
        "unix-socket",
        "--unix-socket",
        socket,
    ]
    .map(String::from)
    .into();
    let mut child =
        OwnedService::start(custodian, spec).map_err(|_| anyhow!("Broker startup failed"))?;
    let mut observed = None;
    let outcome = async {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let status = child.status()?;
                ensure!(status.running, "Broker exited");
                if let Ok(endpoint) = Socket::observe(Path::new(socket))
                    && ready(&target, &token, status.pid).await.is_ok()
                    && Socket::observe(Path::new(socket))? == endpoint
                {
                    observed = Some(endpoint);
                    return Ok::<_, anyhow::Error>(());
                }
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
        })
        .await??;
        ensure!(child.status()?.running, "Broker exited");
        if let Some(candidate) = candidate {
            candidate.confirm(w)?;
        } else {
            w.verify_broker_runtime_probe(&target, &token)?;
        }
        Ok::<_, anyhow::Error>(())
    }
    .await;
    if let Err(e) = outcome {
        child.stop()?;
        if let Some(endpoint) = observed {
            endpoint.remove()?;
        }
        return Err(e);
    }
    Ok(Peer {
        program,
        signing: Some(signing),
        socket: observed,
        child,
        target,
        token,
    })
}

#[cfg(test)]
mod tests {
    use super::Socket;
    use std::os::unix::net::UnixListener;
    #[test]
    fn cleanup_preserves_replaced_socket() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("peer.sock");
        let original = UnixListener::bind(&path).unwrap();
        let held = Socket::observe(&path).unwrap();
        std::fs::rename(&path, root.path().join("old.sock")).unwrap();
        let other = UnixListener::bind(&path).unwrap();
        assert!(held.remove().is_err());
        assert!(path.exists());
        drop((original, other));
    }
}
