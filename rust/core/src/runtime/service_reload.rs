use super::*;
impl Runtime {
    /// A remembered pid alone cannot establish that the custodian is live.
    pub fn reload_owner(&mut self, id: &str) -> Result<()> {
        let owner = self.saved.owners.get(id).context("missing service owner")?;
        let state = self
            .live
            .get_mut(id)
            .context("service stopped")?
            .process
            .status()?;
        ensure!(state.running && state.pid == *owner, "owner changed");
        Ok(())
    }
    pub(super) fn reload_identity(&self, id: &str) -> Result<(u32, u64)> {
        ensure!(self.running(id), "no live service");
        Ok((
            *self.saved.owners.get(id).context("missing owner")?,
            *self.saved.launches.get(id).context("missing launch")?,
        ))
    }
}
