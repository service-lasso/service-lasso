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

pub struct Peer {
    child: OwnedService,
    target: String,
    token: String,
}
impl Peer {
    pub async fn check(&mut self, w: &Workspace) -> Result<()> {
        ensure!(self.child.status()?.running, "Broker unavailable");
        w.verify_broker_runtime_probe(&self.target, &self.token)?;
        ready(&self.target, &self.token).await
    }
    pub fn stop(mut self) -> Result<()> {
        self.child.stop()?;
        Ok(())
    }
}
async fn ready(target: &str, token: &str) -> Result<()> {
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
        .map_err(|_| anyhow!("Broker binding failed"))?;
    let status = client
        .status()
        .await
        .map_err(|_| anyhow!("Broker unavailable"))?;
    ensure!(status.ready && status.key_available, "Broker unavailable");
    Ok(())
}

fn acquire(catalog: &Path, cache: &Path) -> lasso_catalog::Result<PathBuf> {
    const PIN: &str = "5827a621bca6173d2d578e1acf9a4f074fc836bc5c89e73a15aedbf259124614";
    // Independent executable digest from the pinned archive. A rewritten cache receipt cannot authorize a different peer.
    const EXECUTABLE: &str = "555c23a6f0925e34351e797f414c3a58db67aaa889a4c7462de8b000dcd2bf9a";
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
    ensure!(
        cfg!(target_arch = "x86_64") && w.broker_setup_state()? == BrokerSetupState::Fresh,
        "fresh Linux workspace required"
    );
    let catalog = catalog.to_owned();
    let cache = cache.to_owned();
    let program = tokio::task::spawn_blocking(move || acquire(&catalog, &cache))
        .await?
        .map_err(anyhow::Error::from_boxed)?;
    let (token, signing, master) = (secret()?, secret()?, secret()?);
    let (directory, socket) = w.create_broker_identity(
        &chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        [&token, &signing, &master],
    )?;
    let path = |name: &str| directory.join(name).to_string_lossy().into_owned();
    let env = [
        ("PATH", String::new()),
        ("SECRETSBROKER_MODE", "production".into()),
        ("SECRETSBROKER_STATE", "ready".into()),
        ("SECRETSBROKER_API_TOKEN", token.clone()),
        ("SECRETSBROKER_MASTER_KEY", master),
        ("SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY", signing),
        ("SECRETSBROKER_STORE_PATH", path("store.json")),
        ("SECRETSBROKER_AUDIT_PATH", path("audit.jsonl")),
        ("SECRETSBROKER_EVENTS_PATH", path("events.jsonl")),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    let mut spec = LaunchSpec {
        program,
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
    OwnedService::run_task(custodian, spec.clone(), Duration::from_secs(15))
        .map_err(|_| anyhow!("Broker initialization failed"))?;
    let socket = socket
        .to_str()
        .ok_or_else(|| anyhow!("private transport unavailable"))?;
    let target = format!("unix:{socket}");
    let candidate = w.broker_enrollment_candidate(&target, &token)?;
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
    let outcome = async {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                ensure!(child.status()?.running, "Broker exited");
                if ready(&target, &token).await.is_ok() {
                    return Ok::<_, anyhow::Error>(());
                }
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
        })
        .await??;
        ensure!(child.status()?.running, "Broker exited");
        candidate.confirm(w)?;
        Ok::<_, anyhow::Error>(())
    }
    .await;
    if let Err(e) = outcome {
        child.stop()?;
        return Err(e);
    }
    Ok(Peer {
        child,
        target,
        token,
    })
}
