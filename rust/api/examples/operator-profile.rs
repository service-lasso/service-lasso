//! Disposable generated-profile trial. No command, credentials or target supplied.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "common/broker_cache.rs"]
mod broker_cache;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    use anyhow::ensure;
    use lasso_api::broker_bootstrap::provision;
    use lasso_state::{BrokerSetupState, open_generated_broker_workspace};
    use std::path::PathBuf;
    let mut args = std::env::args_os().collect::<Vec<_>>();
    let shared = args.last().is_some_and(|arg| arg == "--suite-cache");
    if shared {
        args.pop();
    }
    ensure!(
        args.len() == 2 || (args.len() == 3 && args[2] == "pending"),
        "private rehearsal directory required"
    );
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
    let cache = broker_cache::directory(&dir, shared)?;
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
    let client = peer.operator_client(&w).await?;
    ensure!(
        matches!(
            client.local_operator().await,
            Err(lasso_broker::Error::Denied)
        ),
        "fresh read"
    );
    let generate = || {
        use base64::Engine;
        let mut b = [0; 32];
        getrandom::fill(&mut b).unwrap();
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
    };
    let (token, password) = (generate(), generate());
    let first = client
        .onboard_local_operator(&token, &password)
        .await
        .map_err(|e| anyhow::anyhow!("enrollment: {e:?}"))?;
    ensure!(!first.force_sso() && first.private_material() == (token.as_str(), password.as_str()));
    use lasso_api::operator_profile::Profile;
    let profile = Profile::onboard(&w, &first)?;
    ensure!(
        profile.pending() && profile.verify_token(&token) && profile.verify_password(&password)
    );
    ensure!(!profile.verify_token(&password) && !profile.verify_password(&token));
    let second = client
        .onboard_local_operator(&generate(), &generate())
        .await
        .map_err(|_| anyhow::anyhow!("warm"))?;
    ensure!(first.private_material() == second.private_material());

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
    let reopened = next
        .operator_client(&w)
        .await?
        .local_operator()
        .await
        .map_err(|_| anyhow::anyhow!("restart"))?;
    ensure!(first.private_material() == reopened.private_material());
    let current = Profile::open(&w, &reopened)?;
    ensure!(current.pending());
    if args.len() == 2 {
        current.acknowledge(&w, &reopened)?;
        ensure!(!Profile::onboard(&w, &reopened)?.pending());
        ensure!(
            !workspace
                .join(".service-lasso/local-operator-first-run.json")
                .try_exists()?
        );
    }
    next.stop()?;
    ensure!(std::fs::read(&identity)? == original);
    ensure!(w.broker_setup_state()? == BrokerSetupState::Initialized);
    println!(
        "{}",
        serde_json::json!({"ok":true,"enrolled":true,"duplicateDenied":true,"reopen":true,"stopped":true,"restarted":true,"operator":true,"acknowledged":args.len()==2})
    );
    Ok(())
}
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn main() {
    panic!("unsupported rehearsal host")
}
