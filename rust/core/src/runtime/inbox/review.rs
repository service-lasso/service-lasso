//! Owner-only projection from committed, closed observation facts.
use super::*;
use chrono::{DateTime, SecondsFormat};
pub(super) fn service_id(id: &str) -> bool {
    let body = id.strip_prefix('@').unwrap_or(id);
    !body.is_empty()
        && id.len() <= 128
        && body.as_bytes()[0].is_ascii_alphanumeric()
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
impl Item {
    fn row(&self, id: &str) -> Result<Value> {
        let created = self
            .created
            .and_then(DateTime::from_timestamp_millis)
            .ok_or_else(|| anyhow::anyhow!("legacy event time unavailable"))?;
        let summary = match (self.source, self.severity) {
            (Origin::Broker, _) => "Broker unavailable",
            (Origin::Runtime, _) => "Authentication denied",
            (Origin::Service, Severity::Success) => "Service health recovered",
            (Origin::Service, _) => "Service lifecycle or health failure",
            (Origin::Updater, Severity::Success) => "Update installed",
            (Origin::Updater, _) => "Update failed",
            (Origin::Workflow, Severity::Success) => "Workflow succeeded",
            (Origin::Workflow, _) => "Workflow failed or timed out",
            _ => anyhow::bail!("unsupported observation"),
        };
        Ok(
            json!({"rowId":id,"serviceId":self.service.as_deref().unwrap_or("@runtime"),"kind":self.kind,"source":self.source,"status":self.state,"visibility":self.visibility,"severity":self.severity,"createdAt":created.to_rfc3339_opts(SecondsFormat::Millis,true),"summary":summary,"capabilityIds":[]}),
        )
    }
}
impl Source {
    pub(crate) fn rows(&self) -> Result<Vec<Value>> {
        ensure!(self.available(), "Inbox unavailable");
        let ledger = self
            .ledger
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("missing Inbox"))?;
        ledger
            .items
            .iter()
            .flatten()
            .map(|(id, item)| item.row(id))
            .collect()
    }
}
