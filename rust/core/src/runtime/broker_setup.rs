//! The generated Broker workspace profile never grants legacy adoption.
use super::*;
use lasso_state::BrokerSetupState;

impl Runtime {
    pub fn broker_setup_state(&self) -> Result<BrokerSetupState> {
        self.workspace.broker_setup_state().map_err(Into::into)
    }
    pub(super) fn broker_fresh(&self) -> bool {
        matches!(
            self.workspace.broker_setup_state(),
            Ok(BrokerSetupState::Fresh)
        )
    }
    pub(super) fn broker_effect_allowed(&self) -> Result<()> {
        if self.workspace.read("broker-enrollment")?.is_some() {
            ensure!(
                self.broker_setup_state()? == BrokerSetupState::Initialized,
                "protected Broker initialization required"
            );
        }
        Ok(())
    }
}
