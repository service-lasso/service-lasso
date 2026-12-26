//! Generated-fixture observer; never an API or a source of actor authority.
use anyhow::{Context, Result, ensure};
use lasso_api::Query;
use lasso_api::scheduled::Scheduled;
use lasso_broker::{Auth, Client, Options, resolve};
use lasso_native::runtime::{BrokerProbe, Request, RestartDoctorClaim, RestartDoctorRun, Runtime};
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
    if phase != std::env::var("RESTART_TEST_PHASE").unwrap() {
        return;
    }
    let control = PathBuf::from(std::env::var_os("RESTART_TEST_CONTROL").unwrap());
    fs::write(control.join("held"), b"owned").unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while !control.join("release").is_file() {
        assert!(Instant::now() < deadline, "fixture peer-loss deadline");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn begin(rt: &mut Runtime, n: u32, phase: &str) -> Result<RestartDoctorRun> {
    let binding = rt.restart_doctor_binding("api")?;
    let claim = RestartDoctorClaim {
        operation_id: format!("restart-doctor-operation-{n:032x}"),
        plan_id: format!("restart-doctor-plan-{n:032x}"),
        definition_revision: rt.inventory.digest.clone(),
        generation: rt.revision(),
        epoch: 1,
        expires_at: (chrono::Utc::now() + chrono::Duration::seconds(120))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    };
    rt.begin_restart_doctor(
        "api",
        &binding,
        &hash(&format!("{phase}-{n}")),
        &hash("owned restart fixture actor"),
        &hash("owned restart fixture request"),
        claim,
        &|| true,
    )
}
fn finish(
    rt: &mut Runtime,
    run: &mut RestartDoctorRun,
) -> Result<lasso_native::runtime::RestartDoctorResult> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(result) = rt.poll_restart_doctor(run, 1, &|| true)? {
            return Ok(result);
        }
        ensure!(Instant::now() < end, "restart fixture deadline");
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn run() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("RESTART_TEST_ROOT").context("missing fixture")?);
    let catalog =
        PathBuf::from(std::env::var_os("RESTART_TEST_CATALOG").context("missing fixture")?);
    let custodian =
        PathBuf::from(std::env::var_os("RESTART_TEST_CUSTODIAN").context("missing fixture")?);
    let phase = std::env::var("RESTART_TEST_PHASE")?;
    ensure!(
        matches!(
            phase.as_str(),
            "restart_doctor_stop_intent" | "restart_doctor_launch_intent"
        ),
        "unsupported fixture boundary"
    );
    let state = root.join(".service-lasso/native-state/state.json");
    let before: Value = serde_json::from_slice(&fs::read(&state)?)?;
    let (mut rt, _readers) = Runtime::open_broker_checked(
        &root,
        &catalog,
        &custodian,
        Some(BrokerProbe {
            target: std::env::var("RESTART_TEST_BROKER_TARGET")?,
            token: std::env::var("RESTART_TEST_BROKER_TOKEN")?,
            status: Box::new(probe),
        }),
        |rt| {
            let ops = operations::Operations::load(rt)?;
            let reader = Scheduled::open(rt)?;
            let coverage = reader.coverage()?;
            Ok(((ops, reader), coverage))
        },
    )?;
    let scope = hash("owned restart fixture actor");
    let request = hash("owned restart fixture request");
    let key = hash(&format!("{phase}-2"));
    if std::env::var_os("RESTART_TEST_REOPEN").is_some() {
        let result = rt
            .restart_doctor_result(&key, &scope, &request)?
            .context("missing committed restart")?;
        ensure!(
            result.status == "failed" && !rt.running("api"),
            "reopen repeated effect or lost terminal"
        );
        let after: Value = serde_json::from_slice(&fs::read(&state)?)?;
        ensure!(
            before["documents"]["restart-doctor-v1"] == after["documents"]["restart-doctor-v1"],
            "reopen changed terminal ledger"
        );
        ensure!(
            after["documents"]["lifecycle-v1"]["launches"]["api"] == 1,
            "reopen repeated launch"
        );
        rt.shutdown()?;
        println!(
            "{}",
            json!({"reopened":true,"status":"failed","terminalLedgerUnchanged":true,"repeatedEffects":0})
        );
        return Ok(());
    }
    rt.dispatch(Request {
        action: "configure".into(),
        service_id: Some("api".into()),
        generation: Some(rt.revision()),
        offline: true,
    })?;
    let mut first = begin(&mut rt, 1, &phase)?;
    ensure!(
        finish(&mut rt, &mut first)?.status == "succeeded",
        "initial explicit restart failed"
    );
    let prior = rt.dispatch(Request {
        action: "status".into(),
        service_id: Some("api".into()),
        generation: None,
        offline: true,
    })?["pid"]
        .clone();
    ensure!(prior.is_u64(), "owned initial process required");
    let mut next = begin(&mut rt, 2, &phase)?;
    rt.observe(observe);
    let result = finish(&mut rt, &mut next)?;
    ensure!(
        rt.broker_effect_allowed().is_err() && result.status == "failed",
        "loss did not refuse effect"
    );
    ensure!(
        rt.restart_doctor_result(&key, &scope, &request)?
            .is_some_and(|r| r.status == result.status),
        "terminal result not committed"
    );
    let after: Value = serde_json::from_slice(&fs::read(&state)?)?;
    ensure!(
        after["documents"]["lifecycle-v1"]["launches"]["api"] == 1,
        "lost peer allowed replacement"
    );
    let retained = phase == "restart_doctor_stop_intent";
    ensure!(rt.running("api") == retained, "wrong prior owner state");
    if retained {
        let current = rt.dispatch(Request {
            action: "status".into(),
            service_id: Some("api".into()),
            generation: None,
            offline: true,
        })?;
        ensure!(current["pid"] == prior, "original process replaced");
    }
    rt.shutdown()?;
    println!(
        "{}",
        json!({"actualBrokerLost":true,"boundary":phase,"status":"failed","committedTerminal":true,"priorOwnerRetained":retained,"replacementLaunches":0,"cleanupSettled":true})
    );
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("restart fixture failed: {error:#}");
        std::process::exit(1)
    }
}
