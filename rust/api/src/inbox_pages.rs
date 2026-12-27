//! Supervisor-owned, bounded, actor-scoped Inbox projections.
use super::{Call, Query, Role, Runtime, operations};
use chrono::{DateTime, SecondsFormat, Utc};
use lasso_native::runtime::inbox::Transition;
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
type Reply = (u16, V);
fn deny(status: u16, name: &str) -> Reply {
    (status, json!({"error":name,"code":name}))
}
fn invalid() -> Reply {
    deny(400, "invalid_request")
}
fn stale() -> Reply {
    deny(409, "revision_conflict")
}
fn unavailable() -> Reply {
    deny(503, "source_unavailable")
}
fn digest(value: &impl serde::Serialize) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(value).expect("closed projection"))
    )
}
#[derive(Clone, PartialEq, serde::Serialize)]
struct Binding {
    actor: [u8; 32],
    admin: bool,
    catalog: String,
    query: Vec<(String, String)>,
}
impl Binding {
    fn get(&self, key: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    fn filter(&self) -> &str {
        self.get("filter").unwrap_or("all")
    }
    fn rows(&self, mut rows: Vec<V>) -> Vec<V> {
        let filter = self.filter();
        rows.retain(|r| {
            (r["visibility"]
                == if filter == "hidden" {
                    "hidden"
                } else {
                    "visible"
                })
                && self
                    .get("serviceId")
                    .is_none_or(|s| s.is_empty() || (r["serviceId"] == s && s != "@runtime"))
                && match filter {
                    "all" | "hidden" => true,
                    "unread" => r["status"] == "unread",
                    "updates" => r["kind"] == "update",
                    "errors" => matches!(r["severity"].as_str(), Some("critical" | "error")),
                    _ => r["kind"] == filter,
                }
        });
        if self.admin {
            for row in &mut rows {
                row["capabilityIds"] = json!(["inbox_mark_read", "inbox_set_visibility"]);
            }
        }
        rows.sort_by(|a, b| {
            b["createdAt"]
                .as_str()
                .cmp(&a["createdAt"].as_str())
                .then(a["rowId"].as_str().cmp(&b["rowId"].as_str()))
        });
        rows
    }
}
struct Page {
    binding: Binding,
    revision: String,
    encoded: Box<[u8]>,
    length: usize,
    expires: i64,
    deadline: Instant,
    bytes: usize,
}
impl Page {
    fn cursor(&self, i: usize) -> String {
        format!("cursor-{}", digest(&(&self.revision, self.expires, i)))
    }
    fn read(&self, q: &Query, i: usize, limit: usize) -> Reply {
        let Ok(rows) = serde_json::from_slice::<Vec<V>>(&self.encoded) else {
            return unavailable();
        };
        let end = rows.len().min(i + limit);
        let next = (end < rows.len()).then(|| self.cursor(end));
        let expires = DateTime::from_timestamp_millis(self.expires)
            .unwrap()
            .to_rfc3339_opts(SecondsFormat::Millis, true);
        operations::envelope(
            q,
            json!({"snapshotId":self.revision,"sourceRevision":self.revision,"rows":rows[i..end],"nextCursor":next,"expiresAt":expires,"truncated":false}),
        )
    }
}
pub struct Pages {
    owner: [u8; 16],
    cache: VecDeque<Page>,
}
impl Pages {
    pub fn new() -> anyhow::Result<Self> {
        let mut owner = [0; 16];
        getrandom::fill(&mut owner).map_err(|_| anyhow::anyhow!("owner entropy"))?;
        Ok(Self {
            owner,
            cache: VecDeque::new(),
        })
    }
    fn revision(&self, binding: &Binding, rows: &[V]) -> String {
        format!(
            "projection-{}",
            digest(&(&self.owner, "inbox", binding, rows))
        )
    }
    fn expire(&mut self, now: i64, tick: Instant) {
        self.cache.retain(|p| p.expires > now && p.deadline > tick);
    }
    pub fn handle(&mut self, rt: &mut Runtime, q: &Query, call: &Call) -> Reply {
        let now = Utc::now().timestamp_millis();
        let tick = Instant::now();
        self.expire(now, tick);
        if q.method == "PATCH" {
            return self.edit(rt, q, call);
        }
        let mut binding = Binding {
            actor: call.actor,
            admin: q.role == Role::Admin,
            catalog: q.digest.clone(),
            query: vec![],
        };
        let mut cursor = None;
        for (k, v) in url::form_urlencoded::parse(
            q.target
                .split_once('?')
                .map(|(_, s)| s)
                .unwrap_or_default()
                .as_bytes(),
        ) {
            if k == "cursor" {
                if cursor.replace(v.into_owned()).is_some() {
                    return invalid();
                }
            } else if !matches!(&*k, "limit" | "filter" | "serviceId" | "status" | "action")
                || binding.get(&k).is_some()
            {
                return invalid();
            } else {
                binding.query.push((k.into_owned(), v.into_owned()));
            }
        }
        let Ok(limit @ 1..=25) = binding.get("limit").unwrap_or("25").parse::<usize>() else {
            return invalid();
        };
        if !matches!(
            binding.filter(),
            "all" | "hidden" | "unread" | "system" | "updates" | "service" | "errors" | "workflow"
        ) {
            return invalid();
        }
        let Ok(rows) = rt.inbox_rows() else {
            return unavailable();
        };
        if let Some(cursor) = cursor {
            if cursor.len() != 71 || !cursor.starts_with("cursor-") {
                return invalid();
            }
            for p in self.cache.iter().filter(|p| p.binding == binding) {
                if let Some(i) = (limit..p.length)
                    .step_by(limit)
                    .find(|i| p.cursor(*i) == cursor)
                {
                    return p.read(q, i, limit);
                }
            }
            return deny(409, "binding_stale");
        }
        let rows = binding.rows(rows);
        let revision = self.revision(&binding, &rows);
        if let Some(p) = self.cache.iter().find(|p| p.revision == revision) {
            return p.read(q, 0, limit);
        }
        let encoded = serde_json::to_vec(&rows).unwrap().into_boxed_slice();
        let bytes = encoded.len() + serde_json::to_vec(&binding).unwrap().len();
        if bytes > 1024 * 1024 {
            return unavailable();
        }
        while self.cache.len() >= 128
            || self.cache.iter().map(|p| p.bytes).sum::<usize>() + bytes > 4 * 1024 * 1024
        {
            self.cache.pop_front();
        }
        let page = Page {
            binding,
            revision,
            encoded,
            length: rows.len(),
            expires: now + 60000,
            deadline: tick + Duration::from_secs(60),
            bytes,
        };
        let reply = page.read(q, 0, limit);
        self.cache.push_back(page);
        reply
    }
    fn edit(&self, rt: &mut Runtime, q: &Query, call: &Call) -> Reply {
        let id = q
            .target
            .strip_prefix("/api/operator/v2/inbox/")
            .unwrap_or_default();
        if q.target.contains('?') {
            return invalid();
        }
        if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return deny(404, "not_found");
        }
        let body = &call.body;
        let Some(fields) = body.as_object() else {
            return invalid();
        };
        let Some(revision) = body["expectedRevision"].as_str() else {
            return invalid();
        };
        let op = match (
            body["op"].as_str(),
            body["visibility"].as_str(),
            fields.len(),
        ) {
            (Some("mark_read"), None, 2) => Transition::Read,
            (Some("set_visibility"), Some("visible"), 3) => Transition::Unhide,
            (Some("set_visibility"), Some("hidden"), 3) => Transition::Hide,
            _ => return invalid(),
        };
        let Some(page) = self.cache.iter().find(|p| {
            p.revision == revision
                && p.binding.actor == call.actor
                && p.binding.catalog == q.digest
                && p.binding.admin
        }) else {
            return stale();
        };
        let Ok(rows) = rt.inbox_rows() else {
            return unavailable();
        };
        let current = page.binding.rows(rows);
        if self.revision(&page.binding, &current) != revision {
            return stale();
        }
        if !current.iter().any(|r| r["rowId"] == id) {
            return deny(404, "not_found");
        }
        if page.deadline <= Instant::now() || page.expires <= Utc::now().timestamp_millis() {
            return stale();
        }
        let Ok(item) = rt.review_inbox(id, op) else {
            return unavailable();
        };
        let Ok(rows) = rt.inbox_rows() else {
            return unavailable();
        };
        operations::envelope(
            q,
            json!({"rowId":id,"sourceRevision":self.revision(&page.binding,&page.binding.rows(rows)),"status":item["status"],"visibility":item["visibility"]}),
        )
    }
}

#[test]
fn expiry_and_owner_rotation_revoke_projection() {
    let mut pages = Pages::new().unwrap();
    let binding = Binding {
        actor: [9; 32],
        admin: true,
        catalog: "one".into(),
        query: vec![],
    };
    let revision = pages.revision(&binding, &[]);
    assert_ne!(Pages::new().unwrap().revision(&binding, &[]), revision);
    let tick = Instant::now();
    let seed = || Page {
        binding: binding.clone(),
        revision: revision.clone(),
        encoded: Box::new(*b"[]"),
        length: 0,
        expires: 100,
        deadline: tick + Duration::from_secs(60),
        bytes: 2,
    };
    pages.cache.push_back(seed());
    pages.expire(99, tick);
    assert_eq!(pages.cache.len(), 1);
    pages.expire(100, tick);
    assert!(pages.cache.is_empty());
    pages.cache.push_back(seed());
    pages.expire(1, tick + Duration::from_secs(60));
    assert!(pages.cache.is_empty());
}

pub(super) fn compatibility(rt: &Runtime, q: &Query, d: &lasso_api::Decision) -> Reply {
    if q.method != "GET"
        || !matches!(q.role, Role::Admin | Role::Observer)
        || d.status != 200
        || d.effect.is_some()
        || d.result != json!({"inboxAlias":true})
    {
        return deny(403, "permission_denied");
    }
    let selection = match lasso_api::inbox_alias::select(&q.target) {
        Ok(value) => value,
        Err(code) => return deny(400, code),
    };
    let Ok((items, updated)) = rt.inbox_compatibility() else {
        return unavailable();
    };
    let result = selection.project(&items, &updated);
    if serde_json::to_vec(&result).is_ok_and(|bytes| bytes.len() <= 256 * 1024) {
        (200, result)
    } else {
        unavailable()
    }
}
