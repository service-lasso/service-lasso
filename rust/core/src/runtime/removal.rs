//! Retain-only detachment of a stopped private editor registration.
use super::*;
#[cfg(unix)]
use sha2::{Digest, Sha256};
impl Runtime {
    pub fn removal_revision(&self, id: &str) -> std::result::Result<String, &'static str> {
        let m = self
            .inventory
            .services
            .get(id)
            .ok_or("source_unavailable")?;
        if id.starts_with('@') || id == "echo-service" || m["role"] == "provider" {
            return Err("service_protected");
        }
        if self.running(id)
            || self.retry.contains_key(id)
            || self.saved.desired.contains(id)
            || self.saved.owners.contains_key(id)
        {
            return Err("service_running");
        }
        if self.inventory.services.keys().any(|other| {
            other != id
                && self
                    .inventory
                    .graph
                    .startup(other)
                    .is_ok_and(|dependencies| dependencies.iter().any(|s| s == id))
        }) {
            return Err("service_has_dependents");
        }
        #[cfg(not(unix))]
        return Err("platform_unsupported");
        #[cfg(unix)]
        self.removal_source(id)
            .map(|(_, revision)| revision)
            .map_err(|_| "source_unavailable")
    }
    #[cfg(unix)]
    fn removal_source(&self, id: &str) -> Result<(String, String)> {
        ensure!(
            !self.blocked
                && self.live.is_empty()
                && self.retry.is_empty()
                && self.saved.desired.is_empty()
                && self.saved.owners.is_empty(),
            "active custody"
        );
        let service = &self.inventory.services[id];
        ensure!(
            service.get("artifact").is_none()
                && !self.saved.installed.contains_key(id)
                && !self.releases.contains_key(id)
                && service.get("actions").is_none(),
            "artifact or action custody unsupported"
        );
        ensure!(
            matches!(fs::symlink_metadata(self.inventory.root.join("service-lasso.lock.json")),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
            "locked catalog"
        );
        self.validate_current()?;
        let editor = self.editor.as_ref().context("immutable catalog")?;
        let identity = editor.detach_identity(id)?;
        let hash = Sha256::digest(serde_json::to_vec(&(
            &self.inventory.root,
            &self.physical_root,
            id,
            &self.inventory.digest,
            &identity,
            &self.saved.data_paths,
        ))?);
        Ok((identity, format!("service-removal-{hash:x}")))
    }
    #[cfg(unix)]
    pub fn detach_registration(&mut self, id: &str, expected: &str, key: &str) -> Result<V> {
        self.broker_effect_allowed()?;
        ensure!(
            self.removal_revision(id) == Ok(expected.to_owned()),
            "stale registration"
        );
        let (identity, bound) = self.removal_source(id)?;
        ensure!(bound == expected, "source changed");
        let mut remaining = self.inventory.services.clone();
        remaining.remove(id);
        let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&remaining)?));
        let (platform, arch) = crate::manifest::host();
        let graph: lasso_engine_prototype::Request = serde_json::from_value(
            json!({"schemaVersion":"service-lasso-rust-snapshot.v1","platform":platform,"arch":arch,"services":remaining.values().collect::<Vec<_>>()}),
        )?;
        graph.validate().map_err(anyhow::Error::msg)?;
        let order = graph.global().map_err(anyhow::Error::msg)?;
        (self.observer)("removal_prepared");
        ensure!(
            self.removal_revision(id) == Ok(expected.to_owned()),
            "removal drift"
        );
        let result = (|| -> Result<V> {
            self.editor
                .as_ref()
                .context("lost catalog")?
                .detach(id, &identity, key)?;
            (self.observer)("removal_detached");
            let next = Inventory::load(&self.inventory.root)?;
            ensure!(
                next.digest == digest && next.services == remaining,
                "detachment not verified"
            );
            self.inventory = next;
            self.order = order;
            self.saved.digest = digest;
            self.persist("registration_detached", None)?;
            Ok(V::Null)
        })();
        if result.is_err() {
            self.blocked = true
        }
        result
    }
    #[cfg(not(unix))]
    pub fn detach_registration(&mut self, _id: &str, _expected: &str, _key: &str) -> Result<V> {
        bail!("platform unsupported")
    }
}
