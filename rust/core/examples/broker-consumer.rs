//! Trusted generated-owner proof driver. Input is a private inherited pipe only.
use anyhow::{Result, ensure};
use lasso_native::runtime::{Runtime, RuntimeAction, broker_consumer::BrokerConnector};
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
fn prior_observation(root: &Path) -> Result<Value> {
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
    Ok(serde_json::from_slice(&fs::read(
        root.join(".service-lasso/native-state/services/run/consumer")
            .join(key)
            .join("observed.json"),
    )?)?)
}
fn interrupted(phase: &str) {
    if phase == "broker_rotation_applied" {
        use std::io::Write;
        println!("{{\"phase\":\"broker_rotation_applied\"}}");
        io::stdout().flush().unwrap();
        loop {
            thread::park();
        }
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
    let previous = if i.mode == "recover" {
        prior_observation(&i.root)?
    } else {
        Value::Null
    };
    let mut rt = if i.mode == "default" {
        Runtime::open_broker(
            &i.root,
            &i.catalog,
            &i.custodian,
            Some(lasso_native::runtime::BrokerProbe {
                target: i.target.clone(),
                token: i.token.clone(),
                status: Box::new(|target, token| {
                    use lasso_broker::{Auth, Client, Options, resolve};
                    let endpoint = resolve(Options {
                        socket: target.strip_prefix("unix:"),
                        ..Default::default()
                    })
                    .map_err(|_| anyhow::anyhow!("invalid endpoint"))?;
                    let client =
                        Client::new(endpoint, Auth::TokenHeader, token, Duration::from_secs(3))
                            .map_err(|_| anyhow::anyhow!("client unavailable"))?;
                    let status = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()?
                        .block_on(client.status())
                        .map_err(|_| anyhow::anyhow!("status unavailable"))?;
                    ensure!(
                        status.ready && status.key_available,
                        "authority unavailable"
                    );
                    Ok(())
                }),
            }),
        )?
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
    if i.mode == "crash" {
        let started = action(&mut rt, "start", Some(&"e".repeat(64)))?;
        observed(&i.root, &rt, &started["pid"])?;
        rt.observe(interrupted);
        rt.rotate_broker_once(rt.revision(), "consumer", "token", &"f".repeat(64))?;
        anyhow::bail!("interruption hook unavailable");
    }
    if i.mode == "recover" {
        let pid = rt.private_output("consumer")?.pid;
        let before = observed(&i.root, &rt, &json!(pid))?;
        ensure!(
            before["digest"] != previous["digest"],
            "applied value recovered"
        );
        ensure!(
            rt.rotate_broker_once(rt.revision(), "consumer", "token", &"f".repeat(64))
                .is_err(),
            "pending rotation must not replay"
        );
        ensure!(
            rt.private_output("consumer")?.pid == pid,
            "pending replay preserves owner"
        );
        let restarted = action(&mut rt, "restart", None)?;
        let after = observed(&i.root, &rt, &restarted["pid"])?;
        ensure!(
            before["digest"] == after["digest"],
            "pending receipt must not repeat mutation"
        );
        rt.shutdown()?;
        return Ok(
            json!({"pendingReplayDenied":true,"freshValueRecovered":true,"noSecondRotation":true}),
        );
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
    rt.dispatch(serde_json::from_value(
        json!({"action":"start","serviceId":"unrelated","generation":rt.revision()}),
    )?)?;
    let unrelated = rt.private_output("unrelated")?.pid;
    let ordinary = rt.private_output("ordinary")?.pid;
    let before = rt.private_output("consumer")?.pid;
    let approved = rt.runtime_targets(RuntimeAction::Reload)?;
    let revision = rt.revision();
    let socket = PathBuf::from(
        i.target
            .strip_prefix("unix:")
            .ok_or_else(|| anyhow::anyhow!("private peer"))?,
    );
    let held = socket.with_extension("2338-held");
    ensure!(!held.exists(), "owned peer hold absent");
    fs::rename(&socket, &held)?;
    let denied = rt
        .apply_runtime(revision, RuntimeAction::Reload, &approved)
        .is_err();
    fs::rename(&held, &socket)?;
    ensure!(
        denied
            && rt.revision() == revision
            && rt.private_output("consumer")?.pid == before
            && rt.private_output("ordinary")?.pid == ordinary
            && rt.private_output("unrelated")?.pid == unrelated,
        "stale Broker reload preserves exact owners and generation"
    );
    ensure!(
        rt.rotate_broker_once(rt.revision(), "consumer", "undeclared", &"c".repeat(64))
            .is_err(),
        "undeclared rotation refused"
    );
    ensure!(
        rt.private_output("consumer")?.pid == before,
        "refused rotation preserves owner"
    );
    let rotation = rt.rotate_broker_once(rt.revision(), "consumer", "token", &"c".repeat(64))?;
    ensure!(
        rotation == json!({"rotated":true,"restarted":["consumer"]}),
        "declared rotation closure"
    );
    let changed = rt.private_output("consumer")?.pid;
    let three = observed(&i.root, &rt, &json!(changed))?;
    ensure!(
        three["digest"] != two["digest"]
            && changed != before
            && rt.private_output("ordinary")?.pid == ordinary
            && rt.private_output("unrelated")?.pid == unrelated,
        "fresh rotated consumer only"
    );
    let replay = rt.rotate_broker_once(rt.revision(), "consumer", "token", &"c".repeat(64))?;
    ensure!(
        rotation == replay && rt.private_output("consumer")?.pid == changed,
        "rotation replay has no effects"
    );
    rt.shutdown()?;
    Ok(
        json!({"staleReloadPreserved":true,"rotationRestart":true,"rotationReplayNoEffects":true,"ordinaryPreserved":true,"otherNamespacePreserved":true,"consumer":true,"warmStable":true,"freshPid":true,"replayNoEffects":true,"optionalAbsent":true,"nativeStatePrivate":true}),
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
