//! Supervisor-only protected setup inspection. No probe input enters policy IPC.
use anyhow::{Result, ensure};
use lasso_broker::{Auth, Client, Options, resolve};
use serde_json::{Value, json};
use std::{path::PathBuf, time::Duration};

pub async fn command(args: &[PathBuf]) -> Result<bool> {
    let Some(mode) = args.first().and_then(|path| path.to_str()) else {
        return Ok(false);
    };
    if !matches!(
        mode,
        "--prepare-broker-workspace" | "--enroll-broker-workspace"
    ) {
        return Ok(false);
    }
    ensure!(
        args.len() == 2 && args[1].is_absolute(),
        "explicit absolute new workspace required"
    );
    if mode == "--prepare-broker-workspace" {
        lasso_state::create_broker_workspace_with(&args[1], |workspace| {
            let inbox = lasso_native::runtime::inbox::fresh_inbox_document(workspace)
                .map_err(|_| lasso_state::Error::Corrupt)?;
            let metrics = lasso_native::runtime::metrics::fresh_metrics_document(workspace)
                .map_err(|_| lasso_state::Error::Corrupt)?;
            Ok(vec![
                lasso_state::Change::put(lasso_native::runtime::inbox::KEY, inbox),
                lasso_state::Change::put(lasso_native::runtime::metrics::KEY, metrics),
            ])
        })?;
        println!("{}", json!({"prepared":true}));
        return Ok(true);
    }
    let mut workspace = lasso_state::open_generated_broker_workspace(&args[1])?;
    let target = std::env::var("LASSO_BROKER_STATUS_TARGET")
        .map_err(|_| anyhow::anyhow!("private Broker enrollment unavailable"))?;
    let token = std::env::var("LASSO_BROKER_STATUS_TOKEN")
        .map_err(|_| anyhow::anyhow!("private Broker enrollment unavailable"))?;
    let candidate = workspace.broker_enrollment_candidate(&target, &token)?;
    check_peer(&target, &token).await?;
    candidate.confirm(&mut workspace)?;
    println!("{}", json!({"enrolled":true}));
    Ok(true)
}

pub(super) fn probe(target: &str, token: &str) -> Result<()> {
    // Runtime executes on the supervisor's dedicated blocking worker.
    tokio::runtime::Handle::current().block_on(check_peer(target, token))
}
async fn check_peer(target: &str, token: &str) -> Result<()> {
    let mut options = Options::default();
    match target.split_once(':') {
        Some(("unix", path)) => options.socket = Some(path),
        Some(("pipe", path)) => options.pipe = Some(path),
        _ => anyhow::bail!("private Broker enrollment unavailable"),
    }
    let client = Client::new(
        resolve(options).map_err(|_| anyhow::anyhow!("private Broker enrollment unavailable"))?,
        Auth::TokenHeader,
        token,
        Duration::from_secs(5),
    )
    .map_err(|_| anyhow::anyhow!("private Broker enrollment unavailable"))?;
    let status = client
        .status()
        .await
        .map_err(|_| anyhow::anyhow!("private Broker enrollment unavailable"))?;
    ensure!(
        status.ready && status.key_available,
        "private Broker enrollment unavailable"
    );
    Ok(())
}

pub fn public_route(method: &str, path: &str) -> bool {
    matches!(
        (method, path),
        ("GET", "/api/setup/status") | ("POST", "/api/setup/bootstrap")
    )
}

pub fn authentication(initialized: bool, mut auth: Value) -> Value {
    auth["policy"]["firstRunPending"] = json!(!initialized);
    // This profile has token sessions, not translated local-operator credentials.
    auth["policy"]["localOperatorConfigured"] = json!(false);
    auth
}

pub fn status(initialized: bool, auth: Value, os_username: &str) -> Value {
    let auth = authentication(initialized, auth);
    json!({"setup":{
        "contractVersion":"service-lasso.setup-status.v1",
        "state":if initialized {"not_required"} else {"setup_required"},
        "setupMode":!initialized,
        "vault":{"required":true,"ready":initialized},
        "operator":{"osUsername":os_username,"identitySource":"vault"},
        "trustBoundary":{"bindHost":"127.0.0.1","localOnly":true,
            "localhostBootstrapAllowed":false,"remoteBootstrapAllowed":false,
            "setupTokenConfigured":false,
            "blockers":if initialized {json!([])} else {json!(["native_broker_provisioning_unavailable"])}},
        "auth":auth
    }})
}

pub(super) fn project(
    call: &super::Call,
    state: &Result<lasso_state::BrokerSetupState>,
) -> Option<(u16, Value)> {
    let route = (call.method.as_str(), call.target.as_str());
    if !public_route(route.0, route.1)
        && !matches!(route, ("GET", "/api/security" | "/api/runtime/security"))
    {
        return None;
    }
    let unavailable = (503, json!({"error":"setup_source_unavailable"}));
    let Ok(state) = state else {
        return Some(unavailable);
    };
    let initialized = *state == lasso_state::BrokerSetupState::Initialized;
    let mut security = lasso_api::discovery::security(call.role);
    Some(match route.1 {
        "/api/setup/bootstrap" if initialized => (409, json!({"error":"setup_not_required"})),
        "/api/setup/bootstrap" => (503, json!({"error":"bootstrap_unavailable"})),
        "/api/setup/status" => match super::os_identity::username() {
            Ok(username) => (200, status(initialized, security["auth"].take(), username)),
            Err(_) => unavailable,
        },
        _ => {
            security["auth"] = authentication(initialized, security["auth"].take());
            (
                200,
                if route.1 == "/api/security" {
                    json!({"security":security})
                } else {
                    security
                },
            )
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn initialized_does_not_reopen_bootstrap_when_broker_is_unavailable() {
        // Availability is deliberately not an input to initialized presence.
        let initialized = status(true, json!({"policy":{}}), "fixture-os-account");
        assert_eq!(initialized["setup"]["vault"]["ready"], true);
        assert_eq!(initialized["setup"]["setupMode"], false);
        assert_eq!(
            initialized["setup"]["trustBoundary"]["localhostBootstrapAllowed"],
            false
        );
        let fresh = status(false, json!({"policy":{}}), "fixture-os-account");
        assert_eq!(fresh["setup"]["state"], "setup_required");
        assert_eq!(fresh["setup"]["vault"]["ready"], false);
        assert_eq!(
            fresh["setup"]["trustBoundary"]["localhostBootstrapAllowed"],
            false
        );
        assert_eq!(fresh["setup"]["auth"]["policy"]["firstRunPending"], true);
    }
}
