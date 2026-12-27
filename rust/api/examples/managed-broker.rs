//! Generated-fixture observer; never an API or a source of actor authority.
use anyhow::{Context, Result, ensure};
use lasso_api::Query;
use lasso_api::scheduled::Scheduled;
use lasso_broker::{Auth, Client, Options, resolve};
use lasso_native::runtime::{BrokerProbe, ManagedUpdateOptions, Request, Runtime};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};
type V = Value;
type CatalogData = (
    Vec<lasso_native::packages::Entry>,
    Option<lasso_native::packages::Resolved>,
);
// Only the unchanged production loader is used. Accidental projection is refused.
fn display(_: &V, _: &str) -> String {
    panic!("qualification does not project catalog rows")
}
#[allow(dead_code)]
#[path = "../src/operations.rs"]
mod operations;
fn hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn probe(target: &str, token: &str) -> Result<()> {
    let socket = target
        .strip_prefix("unix:")
        .context("private Unix probe required")?;
    let options = Options {
        socket: Some(socket),
        ..Options::default()
    };
    let endpoint = resolve(options).map_err(|_| anyhow::anyhow!("peer unavailable"))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let client = Client::new(endpoint, Auth::TokenHeader, token, Duration::from_secs(5))
            .map_err(|_| anyhow::anyhow!("peer unavailable"))?;
        let status = client
            .status()
            .await
            .map_err(|_| anyhow::anyhow!("peer unavailable"))?;
        ensure!(status.ready && status.key_available, "peer unavailable");
        Ok(())
    })
}
fn observe(phase: &str) {
    if phase != std::env::var("MANAGED_TEST_PHASE").unwrap() {
        return;
    }
    let control = PathBuf::from(std::env::var_os("MANAGED_TEST_CONTROL").unwrap());
    fs::write(control.join("held"), b"owned").unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while !control.join("release").is_file() {
        assert!(Instant::now() < deadline, "fixture peer-loss deadline");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn run() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("MANAGED_TEST_ROOT").context("missing fixture")?);
    let catalog =
        PathBuf::from(std::env::var_os("MANAGED_TEST_CATALOG").context("missing fixture")?);
    let custodian =
        PathBuf::from(std::env::var_os("MANAGED_TEST_CUSTODIAN").context("missing fixture")?);
    let phase = std::env::var("MANAGED_TEST_PHASE")?;
    ensure!(
        matches!(phase.as_str(), "managed_stopped" | "managed_finalizing"),
        "unsupported fixture boundary"
    );
    let state_path = root.join(".service-lasso/native-state/state.json");
    let saved: Value = serde_json::from_slice(&fs::read(&state_path)?)?;
    eprintln!("managed_fixture:opening");
    let (mut rt, _readers) = Runtime::open_broker_checked(
        &root,
        &catalog,
        &custodian,
        Some(BrokerProbe {
            target: std::env::var("MANAGED_TEST_BROKER_TARGET")?,
            token: std::env::var("MANAGED_TEST_BROKER_TOKEN")?,
            status: Box::new(probe),
        }),
        |rt| {
            let ops = operations::Operations::load(rt)?;
            let reader = Scheduled::open(rt)?;
            let coverage = reader.coverage()?;
            Ok(((ops, reader), coverage))
        },
    )?;
    if std::env::var_os("MANAGED_TEST_REOPEN").is_some() {
        rt.broker_effect_allowed()?;
        let expected = if phase == "managed_stopped" {
            "failed"
        } else {
            "succeeded"
        };
        let result = rt
            .managed_request_result(&hash(&phase), "pinned", &hash("real Broker-loss request"))?
            .context("missing committed observation")?;
        ensure!(
            result["status"] == expected && !rt.running("pinned"),
            "reopen repeated an effect or lost terminal custody"
        );
        let reopened: Value = serde_json::from_slice(&fs::read(&state_path)?)?;
        ensure!(
            saved["documents"]["managed-updates-v1"] == reopened["documents"]["managed-updates-v1"],
            "terminal ledger changed on reopen"
        );
        ensure!(
            reopened["documents"]["lifecycle-v1"]["launches"]["pinned"]
                == if phase == "managed_stopped" { 1 } else { 2 },
            "reopen repeated launch"
        );
        rt.shutdown()?;
        println!(
            "{}",
            json!({"reopened":true,"status":expected,"terminalLedgerUnchanged":true,"repeatedEffects":0})
        );
        return Ok(());
    }
    eprintln!("managed_fixture:opened");
    rt.dispatch(Request {
        action: "start".into(),
        service_id: Some("pinned".into()),
        generation: Some(rt.revision()),
        offline: true,
    })?;
    let status = rt.dispatch(Request {
        action: "status".into(),
        service_id: Some("pinned".into()),
        generation: None,
        offline: true,
    })?;
    let old = status["pid"].as_u64().context("owned prior required")?;
    let snapshot = root.join(".service-lasso/native-state/state.json");
    let before: Value = serde_json::from_slice(&fs::read(&snapshot)?)?;
    let prior = before["documents"]["lifecycle-v1"]["installed"]["pinned"].clone();
    eprintln!("managed_fixture:started");
    let binding = rt.managed_update_binding("pinned", false, true)?;
    let key = hash(&phase);
    let request = hash("real Broker-loss request");
    rt.observe(observe);
    eprintln!("managed_fixture:applying");
    let result = rt.apply_managed_update(
        rt.revision(),
        &key,
        "pinned",
        &binding,
        &request,
        ManagedUpdateOptions {
            force: false,
            restart: true,
        },
    )?;
    eprintln!("managed_fixture:settled");
    ensure!(
        rt.broker_effect_allowed().is_err(),
        "actual peer must be unavailable"
    );
    let expected = if phase == "managed_stopped" {
        "failed"
    } else {
        "succeeded"
    };
    ensure!(result["status"] == expected, "terminal outcome mismatch");
    ensure!(
        rt.managed_request_result(&key, "pinned", &request)? == Some(result.clone()),
        "terminal observation not committed"
    );
    let after: Value = serde_json::from_slice(&fs::read(&snapshot)?)?;
    if phase == "managed_stopped" {
        ensure!(
            !rt.running("pinned")
                && after["documents"]["lifecycle-v1"]["installed"]["pinned"] == prior
                && after["documents"]["lifecycle-v1"]["launches"]["pinned"] == 1,
            "lost peer allowed a new effect"
        );
    } else {
        let current = rt.dispatch(Request {
            action: "status".into(),
            service_id: Some("pinned".into()),
            generation: None,
            offline: true,
        })?;
        ensure!(
            current["running"] == true
                && current["pid"].as_u64().is_some_and(|pid| pid != old)
                && after["documents"]["lifecycle-v1"]["launches"]["pinned"] == 2,
            "completed replacement not observed"
        );
    }
    rt.shutdown()?;
    println!(
        "{}",
        json!({"actualBrokerLost":true,"boundary":phase,"status":expected,"committedTerminal":true,"cleanupSettled":true})
    );
    Ok(())
}
fn main() {
    if run().is_err() {
        eprintln!("Managed Broker-loss fixture failed");
        std::process::exit(1);
    }
}
