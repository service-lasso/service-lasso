//! Trusted producer callback. No HTTP write interface is exposed.
use anyhow::{Result, anyhow, ensure};
use lasso_broker::{Auth, Client, Options, resolve};
use lasso_native::runtime::{
    BrokerProbe, Runtime,
    inbox::{Fact, Transition},
};
use sha2::{Digest, Sha256};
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
    let state = root.join(".service-lasso/native-state/state.json");
    let before = fs::read(&state)?;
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
    let id = "b".repeat(64);
    let identity = format!(
        "{:x}",
        Sha256::digest(format!("native-inbox:producer-observation:{id}").as_bytes())
    );
    ensure!(
        rt.transition_inbox(rev, &identity, Transition::Read)
            .is_err()
    );
    ensure!(
        rt.observe_inbox_fact(rev, "invalid", Fact::AuthDenied)
            .is_err()
    );
    ensure!(rt.metrics_snapshot("demo").is_err() && before == fs::read(&state)?);
    if matches!(mode, "fresh" | "capacity") {
        ensure!(rt.observe_inbox_fact(rev, &id, Fact::AuthDenied).is_err());
        ensure!(rt.revision() == rev && rt.metrics_snapshot("demo").is_err());
        ensure!(rt.inbox_counts()?["inbox"]["counts"]["total"] == 0);
        rt.shutdown()?;
        ensure!(before == fs::read(state)?);
        return Ok(());
    }
    ensure!(mode == "enrolled");
    rt.observe_inbox_fact(rev, &id, Fact::AuthDenied)?;
    ensure!(rt.revision() == rev + 1 && rt.inbox_counts()?["inbox"]["counts"]["total"] == 1);
    let row = rt.metrics_snapshot("demo")?;
    ensure!(row["process"]["launchCount"] == 0 && row["process"]["stopCount"] == 0);
    rt.transition_inbox(rev + 1, &identity, Transition::Read)?;
    ensure!(rt.revision() == rev + 2 && rt.inbox_counts()?["inbox"]["counts"]["read"] == 1);
    let committed = fs::read(&state)?;
    rt.transition_inbox(rev + 2, &identity, Transition::Read)?;
    rt.observe_inbox_fact(rev + 2, &id, Fact::AuthDenied)?;
    ensure!(rt.revision() == rev + 2 && committed == fs::read(state)?);
    rt.shutdown()?;
    println!("{}", row["provenance"]["epoch"]);
    Ok(())
}
