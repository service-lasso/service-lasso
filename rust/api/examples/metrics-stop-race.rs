//! Trusted producer callback. No HTTP write interface is exposed.
use anyhow::{Result, anyhow, ensure};
use lasso_broker::{Auth, Client, Options, resolve};
use lasso_native::runtime::{BrokerProbe, Request, Runtime};
use std::{fs, path::PathBuf, time::Duration};

fn probe(target: &str, token: &str) -> Result<()> {
    let (socket, pipe) = if let Some(socket) = target.strip_prefix("unix:") {
        (Some(socket), None)
    } else if let Some(pipe) = target.strip_prefix("pipe:") {
        (None, Some(pipe))
    } else {
        return Err(anyhow!("private endpoint"));
    };
    let client = Client::new(
        resolve(Options {
            socket,
            pipe,
            ..Default::default()
        })
        .map_err(|_| anyhow!("endpoint"))?,
        Auth::TokenHeader,
        token,
        Duration::from_secs(3),
    )
    .map_err(|_| anyhow!("client"))?;
    let status = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(client.status())
        .map_err(|_| anyhow!("probe"))?;
    ensure!(status.ready && status.key_available);
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    ensure!(args.len() == 4);
    let root = PathBuf::from(&args[0]);
    let mode = args[3].to_str().ok_or_else(|| anyhow!("mode"))?;
    let authority = if mode == "fresh" {
        None
    } else {
        Some(BrokerProbe {
            target: std::env::var("LASSO_BROKER_STATUS_TARGET")?,
            token: std::env::var("LASSO_BROKER_STATUS_TOKEN")?,
            status: probe,
        })
    };
    let mut rt = Runtime::open_broker(
        &root,
        &PathBuf::from(&args[1]),
        &PathBuf::from(&args[2]),
        authority,
    )?;
    let rev = rt.revision();
    rt.dispatch(Request {
        action: "start".into(),
        service_id: Some("demo".into()),
        offline: true,
        generation: Some(rev),
    })?;
    let run = root.join(".service-lasso/native-state/services/run/demo");
    let mut dirs = fs::read_dir(run)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect::<Vec<_>>();
    ensure!(dirs.len() == 1);
    let dir = dirs.pop().unwrap();
    let pending = dir.join("end-run.pending");
    fs::write(&pending, "0")?;
    fs::rename(pending, dir.join("end-run"))?;
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if !rt.private_output("demo")?.running {
            break;
        }
        ensure!(std::time::Instant::now() < deadline, "service did not exit");
        std::thread::sleep(Duration::from_millis(10));
    }
    rt.dispatch(Request {
        action: "stop".into(),
        service_id: Some("demo".into()),
        offline: true,
        generation: Some(rt.revision()),
    })?;
    if std::env::var_os("LASSO_EXPECT_LEGACY_WITNESS").is_some() {
        ensure!(
            rt.metrics_snapshot("demo").is_err(),
            "missing witness must fail closed"
        );
        let path = root.join(".service-lasso/native-state/state.json");
        let state: serde_json::Value = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(
            state["documents"]["service-metrics-v1"]["services"]["demo"]["fault"]
                == "ambiguous_termination"
        );
    } else {
        let row = rt.metrics_snapshot("demo")?;
        ensure!(
            row["process"]["exitCount"] == 1 && row["process"]["stopCount"] == 0,
            "natural exit misclassified"
        );
    }
    rt.shutdown()?;
    Ok(())
}
