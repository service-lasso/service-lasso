//! The generated Broker workspace profile never grants legacy adoption.
use super::*;
use lasso_state::BrokerSetupState;

/// Supplied by the trusted host, never deserialized. The host owns the actual
/// bounded transport. Validate custody on both sides of the private round trip.
pub type ProbeCheck = dyn Fn(&str, &str) -> Result<()> + Send + Sync;
pub struct BrokerProbe {
    pub target: String,
    pub token: String,
    pub status: Box<ProbeCheck>,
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
    pub fn broker_effect_allowed(&self) -> Result<()> {
        if let Some(owner) = &self.broker {
            owner.borrow().verify(&self.workspace)?;
            if self.broker_probe.is_none() {
                return Ok(());
            }
        }
        if self.broker_profile {
            self.broker_probe
                .as_ref()
                .context("protected Broker initialization required")?
                .verify(&self.workspace)?;
        }
        Ok(())
    }
}

impl Runtime {
    /// Trusted supervisor callback, under the existing native lease.
    pub fn initialize_managed<F: FnOnce(&Workspace) -> Result<()>>(
        &mut self,
        enroll: impl FnOnce(&mut Workspace) -> Result<(ManagedBroker, F)>,
    ) -> Result<usize> {
        ensure!(
            self.broker_profile
                && self.broker_probe.is_none()
                && self.broker_pristine()
                && self.broker_setup_state()? == BrokerSetupState::Fresh,
            "setup unavailable"
        );
        self.validate_current()?;
        let plans =
            broker_consumer::managed::producers(&self.inventory.services, &self.workspace_root)?;
        let ((probe, mut connector), finish) = enroll(&mut self.workspace)?;
        probe.verify(&self.workspace)?;
        self.revision = self.workspace.generation()?;
        connector.bind(&self.workspace, &self.workspace_root, &self.custodian)?;
        self.validate_current()?;
        let count = connector.provision_generated(&self.workspace, &plans)?;
        self.validate_current()?;
        probe.verify(&self.workspace)?;
        finish(&self.workspace)?;
        self.broker_probe = Some(probe);
        self.broker = Some(std::cell::RefCell::new(connector));
        Ok(count)
    }
    pub fn with_enrolled_operator<T>(
        &self,
        operation: impl FnOnce(&Workspace) -> Result<T>,
    ) -> Result<T> {
        ensure!(self.broker_profile && !self.blocked, "operator unavailable");
        self.broker_effect_allowed()?;
        operation(&self.workspace)
    }
}
