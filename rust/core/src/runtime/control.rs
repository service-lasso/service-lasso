//! Native supervisor discovery and confirmed shutdown admission.
use super::*;
use lasso_state::NativeInstance;
const KEY: &str = "runtime-control-v1";
fn lower_hex(text: &str, size: usize) -> bool {
    text.len() == size
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(super) fn validate(workspace: &Workspace) -> Result<Vec<V>> {
    let Some(value) = workspace.read(KEY)? else {
        return Ok(Vec::new());
    };
    ensure!(
        value.as_object().is_some_and(|v| v.len() == 2) && value["schemaVersion"] == 1,
        "invalid native control ledger"
    );
    let rows = value["rows"]
        .as_array()
        .context("invalid native control ledger")?;
    ensure!(rows.len() <= 128, "native control capacity");
    let generation = workspace.generation()?;
    let mut ids = BTreeSet::new();
    for row in rows {
        ensure!(
            row.as_object().is_some_and(|v| v.len() == 6)
                && row["action"] == "shutdown"
                && row["status"] == "accepted"
                && row["requestId"]
                    .as_str()
                    .is_some_and(|s| lower_hex(s, 32) && ids.insert(s.to_string()))
                && row["actor"].as_str().is_some_and(|s| lower_hex(s, 64))
                && row["instanceId"].as_str().is_some_and(|s| s
                    .strip_prefix("native-owner-")
                    .is_some_and(|s| lower_hex(s, 32)))
                && row["revision"].as_u64().is_some_and(|r| r <= generation),
            "invalid native control record"
        );
    }
    Ok(rows.clone())
}
pub fn instance_catalog_id(inventory: &Inventory) -> Result<String> {
    Ok(lasso_state::native_catalog_id(&inventory.root)?)
}

impl Runtime {
    pub fn publish_instance(&mut self, id: &str, api: &str) -> Result<NativeInstance> {
        ensure!(!self.blocked, "reopen required");
        let record = NativeInstance {
            schema_version: 1,
            workspace_id: self.workspace.native_workspace_id()?,
            services_id: instance_catalog_id(&self.inventory)?,
            instance_id: id.into(),
            api: api.into(),
        };
        let outcome = self.workspace.publish_native_instance(&record);
        if outcome.is_err() {
            self.blocked = true;
        }
        outcome?;
        Ok(record)
    }
    pub fn confirm_shutdown(
        &mut self,
        revision: u64,
        instance: &NativeInstance,
        actor: &str,
        request_id: &str,
    ) -> Result<()> {
        ensure!(
            !self.blocked
                && revision == self.revision
                && lower_hex(actor, 64)
                && lower_hex(request_id, 32),
            "invalid native shutdown binding"
        );
        ensure!(
            lasso_state::read_native_instance(&self.workspace_root)?.as_ref() == Some(instance)
                && instance.workspace_id == self.workspace.native_workspace_id()?
                && instance.services_id == instance_catalog_id(&self.inventory)?,
            "stale native shutdown binding"
        );
        let mut rows = validate(&self.workspace)?;
        ensure!(
            rows.len() < 128 && !rows.iter().any(|v| v["requestId"] == request_id),
            "native control capacity"
        );
        rows.push(json!({"action":"shutdown","status":"accepted","requestId":request_id,"actor":actor,"instanceId":instance.instance_id,"revision":revision}));
        let next = self.workspace.commit(
            revision,
            vec![Change::put(KEY, json!({"schemaVersion":1,"rows":rows}))],
        );
        if next.is_err() {
            self.blocked = true;
        }
        self.revision = next?;
        Ok(())
    }
}
