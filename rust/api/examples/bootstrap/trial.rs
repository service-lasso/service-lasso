//! Disposable generated-profile trial. No command, credentials or target supplied.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    use anyhow::ensure;
    use lasso_api::broker_bootstrap::provision;
    use lasso_state::{BrokerSetupState, open_generated_broker_workspace};
    use std::path::PathBuf;
    let args = std::env::args_os().collect::<Vec<_>>();
    ensure!(args.len() == 2, "private rehearsal directory required");
    let dir = PathBuf::from(&args[1]);
    ensure!(
        dir.canonicalize()? == dir
            && dir
                .file_name()
                .and_then(|v| v.to_str())
                .is_some_and(|n| n.starts_with("lasso-bootstrap-")),
        "generated directory required"
    );
    let workspace = dir.join("workspace");
    let catalog = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../services");
    let cache = dir.join("cache");
    let custodian = std::env::current_exe()?
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lasso-process-custodian");
    let mut w = open_generated_broker_workspace(&workspace)?;
    ensure!(w.broker_setup_state()? == BrokerSetupState::Fresh);
    let mut peer = provision(&mut w, &catalog, &cache, &custodian).await?;
    peer.check(&w).await?;
    ensure!(w.broker_setup_state()? == BrokerSetupState::Initialized);
    ensure!(
        provision(&mut w, &catalog, &cache, &custodian)
            .await
            .is_err()
    );
    drop(w);
    let mut w = open_generated_broker_workspace(&workspace)?;
    peer.check(&w).await?;
    let identity = workspace.join(".service-lasso/secretsbroker/runtime-credentials.json");
    let original = std::fs::read(&identity)?;
    let start = lasso_api::broker_bootstrap::restart;
    ensure!(
        start(&mut w, &workspace, &catalog, &cache, &custodian)
            .await
            .is_err()
    );
    peer.check(&w).await?;
    peer.stop()?;
    drop(w);
    let mut w = open_generated_broker_workspace(&workspace)?;
    let mut next = start(&mut w, &workspace, &catalog, &cache, &custodian).await?;
    next.check(&w).await?;
    next.stop()?;
    ensure!(std::fs::read(&identity)? == original);
    ensure!(w.broker_setup_state()? == BrokerSetupState::Initialized);
    println!(
        "{}",
        serde_json::json!({"ok":true,"enrolled":true,"duplicateDenied":true,"reopen":true,"stopped":true,"restarted":true})
    );
    Ok(())
}
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn main() {
    panic!("unsupported rehearsal host")
}
