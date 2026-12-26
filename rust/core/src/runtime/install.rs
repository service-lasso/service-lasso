//! Existing service installation owner; adapter work does not create a second installer.
use super::*;

impl Runtime {
    pub fn can_install(&self, id: &str) -> bool {
        !self.running(id)
            && !self.retry.contains_key(id)
            && self
                .inventory
                .services
                .get(id)
                .is_some_and(|m| resolve(m, &Host::current()).is_ok())
    }
    pub(super) fn install(&mut self, id: &str, offline: bool) -> Result<V> {
        ensure!(
            self.can_install(id),
            "requires a stopped service with a valid artifact"
        );
        self.validate_current()?;
        let receipt = self.acquire(id, offline)?;
        self.saved
            .selections
            .insert(id.into(), selection_id(&self.inventory.services[id])?);
        self.saved
            .installed
            .insert(id.into(), receipt.sha256.clone());
        self.persist("installed", Some(id))?;
        let state = self.status(id)?;
        Ok(
            json!({"serviceId":id,"sha256":receipt.sha256,"reused":receipt.reused,"size":receipt.size,
                "installed":state["installed"],"configured":state["configured"],"running":state["running"]}),
        )
    }
}
