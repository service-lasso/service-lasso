//! Provision only current generated exports under the held private peer.
use super::*;

pub(in crate::runtime) fn producers(
    services: &BTreeMap<String, V>,
    root: &Path,
) -> Result<Vec<Policy>> {
    use sha2::{Digest, Sha256};
    let scope = format!(
        "slw_{:x}",
        Sha256::digest(
            root.to_str()
                .context("workspace path")?
                .to_lowercase()
                .as_bytes()
        )
    );
    let mut plans = Vec::new();
    let mut refs = BTreeSet::new();
    for m in services.values() {
        if let Some(policy) = Policy::parse(m, &scope[..28]).map_err(unavailable)? {
            public_manifest(m, &policy)?;
            let Some(write) = policy.writeback() else {
                continue;
            };
            if write.generated_secrets.is_empty() {
                continue;
            }
            for item in &write.generated_secrets {
                let export = policy
                    .exports()
                    .iter()
                    .find(|x| x.reference == item.reference)
                    .context("undeclared producer")?;
                ensure!(
                    refs.insert(format!("{}/{}", export.namespace, export.reference)),
                    "ambiguous producer"
                );
            }
            plans.push(policy);
        }
    }
    Ok(plans)
}

impl BrokerConnector {
    #[cfg(target_os = "linux")]
    pub fn require_peer(mut self, pid: u32) -> Result<Self> {
        self.client = self.client.require_unix_pid(pid).map_err(unavailable)?;
        Ok(self)
    }
    pub(in crate::runtime) fn provision_generated(
        &mut self,
        w: &Workspace,
        plans: &[Policy],
    ) -> Result<usize> {
        let mut count = 0;
        for plan in plans {
            ensure!(plan.workspace() == self.workspace, "wrong workspace");
            self.verify(w)?;
            count += self
                .runtime
                .block_on(self.client.provision_declared(plan, &mut self.issuer))
                .map_err(unavailable)?;
        }
        self.verify(w)?;
        Ok(count)
    }
}
