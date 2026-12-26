//! Fixed management inventory. Never resolve a value or return peer JSON.
use super::{
    Client, Error,
    lifecycle::{Operation, reference},
};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Debug, PartialEq, Eq)]
pub struct Metadata {
    pub reference: String,
    pub provider: String,
    pub status: String,
}
fn source(name: &str) -> bool {
    if name == "management:create:broker_generated" {
        return true;
    }
    name.len() <= 128
        && name.split(':').count() <= 2
        && name.split(':').all(|s| {
            s.as_bytes()
                .first()
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'@')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
        })
}
fn project(body: &Value) -> Option<Vec<Metadata>> {
    if body["outcome"] != "ready" {
        return None;
    }
    let mut seen = BTreeSet::new();
    body["results"]
        .as_array()?
        .iter()
        .take(10001)
        .map(|v| {
            let name = v["ref"].as_str()?;
            let provider = v["sourceId"].as_str()?;
            let state = v["state"].as_str()?;
            if !reference(name)
                || !source(provider)
                || !seen.insert(name)
                || seen.len() > 10000
                || !matches!(
                    state,
                    "present"
                        | "missing"
                        | "denied"
                        | "auth_required"
                        | "revoked"
                        | "reconnect_required"
                        | "config_error"
                        | "degraded"
                        | "disabled"
                )
            {
                return None;
            }
            Some(Metadata {
                reference: name.into(),
                provider: provider.into(),
                status: state.into(),
            })
        })
        .collect()
}
impl Client {
    pub async fn inventory(&self) -> Result<Vec<Metadata>, Error> {
        let body = tokio::time::timeout(
            self.deadline,
            self.connect(Operation::Inventory, Vec::new()),
        )
        .await
        .map_err(|_| Error::Timeout)??;
        project(&body).ok_or(Error::InvalidResponse)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn reject_unknown_duplicate_or_unbounded_records() {
        assert!(source("management:create:broker_generated"));
        for bad in [
            "management:create:other",
            "management:create:broker_generated:more",
            "management:create:broker_generated\n",
            "management:edit:broker_generated",
        ] {
            assert!(!source(bad));
        }
        let row = json!({"ref":"example/db","state":"missing","sourceId":"management:edit","value":"PRIVATE"});
        let parse = |rows: Vec<Value>| project(&json!({"outcome":"ready","results":rows}));
        assert_eq!(parse(vec![row.clone()]).unwrap()[0].status, "missing");
        assert!(parse(vec![row.clone(), row.clone()]).is_none());
        for (field, text) in [
            ("ref", "a/../b"),
            ("ref", "x//y"),
            ("state", "unknown"),
            ("sourceId", "../private"),
            ("sourceId", "a:b:c"),
            ("sourceId", "x:.."),
            ("sourceId", "a\n"),
        ] {
            let mut invalid = row.clone();
            invalid[field] = json!(text);
            assert!(parse(vec![row.clone(), invalid]).is_none());
        }
        let rows = (0..10001)
            .map(|n| json!({"ref":n.to_string(),"state":"present","sourceId":"local-store"}))
            .collect();
        assert!(parse(rows).is_none());
        assert!(project(&json!({"outcome":"failed","results":[]})).is_none());
    }
}
