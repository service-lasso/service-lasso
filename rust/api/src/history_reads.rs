//! Supervisor-only projections. Never send editor backups to a policy worker.
use super::{Query, Runtime, V, json};
use chrono::Utc;
use lasso_api::config_history::compare;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};
type Failure = (u16, &'static str);
const STALE: Failure = (409, "binding_stale");
const INVALID: Failure = (400, "invalid_request");
const MISSING: Failure = (404, "not_found");
const UNAVAILABLE: Failure = (503, "source_unavailable");
#[derive(Default)]
pub struct Pages(BTreeMap<String, Instant>);
impl Pages {
    pub fn read(
        &mut self,
        rt: &Runtime,
        q: &Query,
        id: &str,
        action: &str,
        actor: &[u8; 32],
    ) -> (u16, V) {
        match self.project(rt, q, id, action, actor) {
            Ok(data) => (
                200,
                json!({"contractVersion":"service-lasso-operator.v2","requestId":q.request_id,"generatedAt":Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"data":data}),
            ),
            Err((code, error)) => (code, json!({"error":error,"code":error})),
        }
    }
    fn project(
        &mut self,
        rt: &Runtime,
        q: &Query,
        id: &str,
        action: &str,
        actor: &[u8; 32],
    ) -> Result<V, Failure> {
        let (path, query) = q.target.split_once('?').unwrap_or((&q.target, ""));
        if action != "history" && !query.is_empty() {
            return Err(INVALID);
        }
        if action == "drift" {
            return rt.operator_drift(id).map_err(|_| UNAVAILABLE);
        }
        let source = rt.config_document(id).map_err(|_| UNAVAILABLE)?;
        let revisions = source["revisions"].as_array().ok_or(UNAVAILABLE)?;
        let mut ids = BTreeSet::new();
        if !revisions
            .iter()
            .all(|r| r["id"].as_str().is_some_and(|k| ids.insert(k)))
        {
            return Err(UNAVAILABLE);
        }
        if action == "diff" {
            let rev = path
                .strip_suffix("/diff")
                .and_then(|s| s.split_once("/config/backups/"))
                .map(|(_, k)| k)
                .ok_or(MISSING)?;
            let row = revisions.iter().find(|r| r["id"] == rev).ok_or(MISSING)?;
            let diff = compare(
                row["content"].as_str().ok_or(UNAVAILABLE)?,
                source["content"].as_str().ok_or(UNAVAILABLE)?,
            )
            .map_err(|_| UNAVAILABLE)?;
            return Ok(
                json!({"serviceId":id,"revisionId":rev,"backupHash":row["previousHash"],"currentHash":source["hash"],"lines":diff["lines"],"truncated":diff["truncated"]}),
            );
        }
        let mut limit = None;
        let mut cursor = None;
        for (key, value) in form_urlencoded::parse(query.as_bytes()) {
            match key.as_ref() {
                "limit" if limit.is_none() => {
                    limit = Some(
                        value
                            .parse::<usize>()
                            .ok()
                            .filter(|n| (1..=25).contains(n))
                            .ok_or(INVALID)?,
                    )
                }
                "cursor" if cursor.is_none() => cursor = Some(value.into_owned()),
                _ => return Err(INVALID),
            }
        }
        let limit = limit.unwrap_or(25);
        let rows:Vec<_>=revisions.iter().map(|r|json!({"revisionId":r["id"],"createdAt":r["createdAt"],"actor":r["actor"],"reason":r["reason"],"previousHash":r["previousHash"],"currentHash":r["currentHash"],"validationStatus":r["validationStatus"]})).collect();
        let binding = serde_json::to_vec(&(actor, &q.binding, id, &source["hash"], &rows))
            .map_err(|_| UNAVAILABLE)?;
        let now = Instant::now();
        self.0.retain(|_, until| *until > now);
        let token = |offset: usize, expires: i64| {
            format!(
                "{:x}:{offset}:{expires}",
                Sha256::digest(
                    [
                        binding.as_slice(),
                        &offset.to_be_bytes(),
                        &expires.to_be_bytes()
                    ]
                    .concat()
                )
            )
        };
        let (offset, expires, until) = if let Some(c) = cursor.filter(|s| !s.is_empty()) {
            let mut parts = c.split(':');
            if !parts
                .next()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(INVALID);
            }
            let offset = parts.next().and_then(|s| s.parse().ok()).ok_or(INVALID)?;
            let expires = parts.next().and_then(|s| s.parse().ok()).ok_or(INVALID)?;
            if parts.next().is_some() {
                return Err(INVALID);
            }
            if offset >= rows.len()
                || c != token(offset, expires)
                || expires <= Utc::now().timestamp_millis()
            {
                return Err(STALE);
            }
            (offset, expires, *self.0.get(&c).ok_or(STALE)?)
        } else {
            (
                0,
                Utc::now().timestamp_millis() + 60000,
                now + Duration::from_secs(60),
            )
        };
        let end = (offset + limit).min(rows.len());
        let next = if end < rows.len() {
            let next = token(end, expires);
            if self.0.len() >= 128 && !self.0.contains_key(&next) {
                let old = self.0.iter().min_by_key(|(_, d)| *d).unwrap().0.clone();
                self.0.remove(&old);
            }
            self.0.insert(next.clone(), until);
            Some(next)
        } else {
            None
        };
        Ok(
            json!({"serviceId":id,"revisions":rows[offset..end],"page":{"nextCursor":next},"currentHash":source["hash"]}),
        )
    }
}
