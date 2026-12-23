//! Trusted generated-owner proof driver. Input is a private inherited pipe only.
use anyhow::{Result, ensure};
use lasso_native::runtime::{Runtime, broker_consumer::BrokerConnector};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    root: PathBuf,
    catalog: PathBuf,
    custodian: PathBuf,
    program: PathBuf,
    sha256: String,
    target: String,
    token: String,
    signing_key: String,
    binding_kind: String,
    binding_subject: String,
    mode: String,
}
fn connector(i: &Input) -> Result<BrokerConnector> {
    BrokerConnector::new(
        i.target.clone(),
        i.token.clone(),
        i.program.clone(),
        i.sha256.clone(),
        i.signing_key.clone(),
        lasso_broker::TransportBinding {
            kind: i.binding_kind.clone(),
            subject: i.binding_subject.clone(),
        },
    )
}
fn action(rt: &mut Runtime, action: &str, key: Option<&str>) -> Result<Value> {
    let q = serde_json::from_value(
        json!({"action":action,"serviceId":"consumer","generation":rt.revision()}),
    )?;
    match key {
        Some(k) => rt.execute_once(q, k),
        None => rt.dispatch(q),
    }
}
fn observed(root: &Path, rt: &Runtime, wanted: &Value) -> Result<Value> {
    let state: Value = serde_json::from_slice(&fs::read(
        root.join(".service-lasso/native-state/state.json"),
    )?)?;
    let key = state["documents"]["lifecycle-v1"]["data_paths"]["consumer"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("owned path"))?;
    ensure!(
        key.len() == 64 && key.bytes().all(|v| v.is_ascii_hexdigit()),
        "owned path"
    );
    let file = root
        .join(".service-lasso/native-state/services/run/consumer")
        .join(key)
        .join("observed.json");
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        if let Ok(bytes) = fs::read(&file)
            && let Ok(value) = serde_json::from_slice::<Value>(&bytes)
            && &value["pid"] == wanted
        {
            return Ok(value);
        }
        ensure!(
            Instant::now() < until && rt.running("consumer"),
            "observation unavailable"
        );
        thread::sleep(Duration::from_millis(10));
    }
}
fn run() -> Result<Value> {
    let mut bytes = Vec::new();
    io::stdin().take(65537).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 65536, "private input bound");
    let i: Input = serde_json::from_slice(&bytes)?;
    if i.mode == "admit" {
        let denied =
            Runtime::open_broker_consumer(&i.root, &i.catalog, &i.custodian, connector(&i)?)
                .is_err();
        return Ok(json!({"denied":denied}));
    }
    let mut rt = if i.mode == "default" {
        Runtime::open_broker_profile(&i.root, &i.catalog, &i.custodian)?
    } else {
        Runtime::open_broker_consumer(&i.root, &i.catalog, &i.custodian, connector(&i)?)?
    };
    if matches!(i.mode.as_str(), "default" | "missing") {
        ensure!(
            action(&mut rt, "start", None).is_err()
                && !rt.running("ordinary")
                && !rt.running("consumer"),
            "preflight refusal"
        );
        rt.shutdown()?;
        return Ok(json!({"preflightDenied":true,"noDependencyEffects":true}));
    }
    ensure!(i.mode == "run", "closed proof command");
    let first = action(&mut rt, "start", Some(&"a".repeat(64)))?;
    let one = observed(&i.root, &rt, &first["pid"])?;
    ensure!(
        one["optionalAbsent"] == true
            && one["nativeStatePrivate"] == true
            && one["pid"] == first["pid"],
        "observed owner"
    );
    let replay = action(&mut rt, "start", Some(&"a".repeat(64)))?;
    ensure!(first == replay, "recorded flags");
    action(&mut rt, "stop", None)?;
    let skipped = action(&mut rt, "start", Some(&"a".repeat(64)))?;
    ensure!(
        skipped == first && !rt.running("consumer"),
        "replay must not start"
    );
    drop(rt);
    let mut rt = Runtime::open_broker_consumer(&i.root, &i.catalog, &i.custodian, connector(&i)?)?;
    let second = action(&mut rt, "start", Some(&"b".repeat(64)))?;
    let two = observed(&i.root, &rt, &second["pid"])?;
    ensure!(
        one["digest"] == two["digest"]
            && one["pid"] != second["pid"]
            && two["pid"] == second["pid"],
        "warm verified consumer"
    );
    rt.shutdown()?;
    Ok(
        json!({"consumer":true,"warmStable":true,"freshPid":true,"replayNoEffects":true,"optionalAbsent":true,"nativeStatePrivate":true,"digest":two["digest"]}),
    )
}
fn main() {
    match run() {
        Ok(value) => println!("{value}"),
        Err(_) => {
            eprintln!("private native Broker consumer proof unavailable");
            std::process::exit(1);
        }
    }
}
