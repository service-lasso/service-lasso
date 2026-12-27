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

impl Runtime {
    /// Reconstruct compatibility fields from the closed observation and the
    /// committed recent receipt. The public chain alone does not identify a row.
    pub fn inbox_compatibility(&self) -> Result<(Vec<V>, String)> {
        let rows = self.inbox_rows()?;
        self.verify_inbox_reviews()?;
        let mut items = Vec::new();
        for row in rows {
            let created = row["createdAt"].as_str().context("missing creation")?;
            let mut updated = created;
            let mut read = None;
            let mut visibility = None;
            for receipt in &self.saved.audit {
                if receipt["key"] != row["rowId"] {
                    continue;
                }
                let field = match receipt["action"].as_str() {
                    Some("operator.inbox.mark_read") => &mut read,
                    Some("operator.inbox.set_visibility") => &mut visibility,
                    _ => continue,
                };
                let at = receipt["at"].as_str().context("missing review time")?;
                ensure!(
                    receipt["serviceId"] == row["serviceId"]
                        && receipt["ok"] == true
                        && chrono::DateTime::parse_from_rfc3339(at).is_ok()
                        && at >= created,
                    "unverified review"
                );
                *field = Some(at);
                updated = updated.max(at);
            }
            ensure!(
                (row["status"] == "read") == read.is_some(),
                "missing read receipt"
            );
            let hidden = row["visibility"] == "hidden";
            ensure!(
                !hidden || visibility.is_some(),
                "missing visibility receipt"
            );
            let related = if row["serviceId"] == "@runtime" {
                V::Null
            } else {
                json!({"serviceId":row["serviceId"]})
            };
            items.push(json!({"id":row["rowId"],"dedupeKey":row["rowId"],"title":row["summary"],
                "summary":row["summary"],"details":null,"type":row["kind"],"severity":row["severity"],
                "source":row["source"],"state":row["status"],"visibility":row["visibility"],
                "createdAt":created,"updatedAt":updated,"readAt":read,
                "hiddenAt":if hidden{visibility}else{None},"relatedTarget":related,"action":null}));
        }
        items.sort_by(|a, b| b["updatedAt"].as_str().cmp(&a["updatedAt"].as_str()));
        let latest = items
            .first()
            .and_then(|item| item["updatedAt"].as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true));
        Ok((items, latest))
    }
}
