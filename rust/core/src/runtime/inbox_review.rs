use super::inbox::{Source, Transition};
use super::*;
use chrono::{SecondsFormat, Utc};
impl Runtime {
    pub fn inbox_rows(&self) -> Result<Vec<V>> {
        self.inbox_counts()?;
        self.inbox.rows()
    }
    pub fn review_inbox(&mut self, id: &str, action: Transition) -> Result<V> {
        self.audit_ready()?;
        self.inbox_counts()?;
        let mut next = Source::load(self.inbox.document()?);
        next.transition(id, action)?;
        let row = next
            .rows()?
            .into_iter()
            .find(|r| r["rowId"] == id)
            .ok_or_else(|| anyhow::anyhow!("missing Inbox observation"))?;
        let op = match action {
            Transition::Read => "operator.inbox.mark_read",
            Transition::Hide | Transition::Unhide => "operator.inbox.set_visibility",
            Transition::Unread => anyhow::bail!("unsupported review"),
        };
        let event = json!({"at":Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true),"serviceId":row["serviceId"],"action":op,"key":id,"ok":true,"revision":self.revision});
        if let Err(err) = self.saved.history.append(&self.workspace, &event) {
            self.blocked = true;
            return Err(err);
        }
        if self.saved.audit.len() >= 128 {
            self.saved.audit.pop_front();
        }
        self.saved.audit.push_back(event);
        self.inbox = next;
        self.persist("inbox_transition", None)?;
        self.inbox_counts()?;
        Ok(row)
    }
}
