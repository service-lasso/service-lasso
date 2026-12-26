//! The generated Broker workspace profile never grants legacy adoption.
use super::*;
use lasso_state::BrokerSetupState;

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
            ensure!(
                self.broker_setup_state()? == BrokerSetupState::Initialized,
                "protected Broker initialization required"
            );
        }
        Ok(())
    }
}
