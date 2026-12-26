//! The generated Broker workspace profile never grants legacy adoption.
use super::*;
use lasso_state::BrokerSetupState;

/// Supplied by the trusted host, never deserialized. The host owns the actual
/// bounded transport. Validate custody on both sides of the private round trip.
pub struct BrokerProbe {
    pub target: String,
    pub token: String,
    pub status: fn(&str, &str) -> Result<()>,
}
impl BrokerProbe {
    pub(super) fn verify(&self, ws: &Workspace) -> Result<()> {
        ws.verify_broker_runtime_probe(&self.target, &self.token)?;
        (self.status)(&self.target, &self.token)?;
        ws.verify_broker_runtime_probe(&self.target, &self.token)?;
        Ok(())
    }
}
impl Runtime {
    pub fn broker_profile(&self) -> bool {
        self.broker_profile
    }
    pub fn broker_setup_state(&self) -> Result<BrokerSetupState> {
        self.workspace.broker_setup_state().map_err(Into::into)
    }
    pub(super) fn broker_pristine(&self) -> bool {
        self.workspace.broker_initial_snapshot_intact().is_ok()
            && matches!(self.workspace.read(KEY), Ok(None))
    }
    pub(super) fn broker_runtime_effect_allowed(&self, action: RuntimeAction) -> Result<()> {
        if matches!(action, RuntimeAction::StopAll) {
            return Ok(());
        }
        self.broker_effect_allowed()
    }
    pub(super) fn broker_effect_allowed(&self) -> Result<()> {
        if self.broker_profile {
            self.broker_probe
                .as_ref()
                .context("protected Broker initialization required")?
                .verify(&self.workspace)?;
        }
        Ok(())
    }
}
