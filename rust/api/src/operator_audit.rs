//! Operator-v2 paging for the owner's verified lifecycle ledger only.
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub fn claimed(target: &str) -> bool {
    target.split('?').next() == Some("/api/operator/v2/audit")
}
#[derive(Debug, PartialEq)]
pub enum Fault {
    Invalid,
    Stale,
    Unavailable,
}
use Fault::*;
type Result<T> = std::result::Result<T, Fault>;
fn digest(data: &impl serde::Serialize) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(data).expect("closed fields"))
    )
}
fn limit(raw: &str) -> Result<usize> {
    let s = raw.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}');
    let n = match s.as_bytes() {
        [b'0', c, ..] if b"xXbBoO".contains(c) => {
            let radix = match c.to_ascii_lowercase() {
                b'x' => 16,
                b'b' => 2,
                _ => 8,
            };
            let digits = &s[2..];
            if digits.starts_with('+') {
                return Err(Invalid);
            }
            u32::from_str_radix(digits, radix).map_err(|_| Invalid)? as f64
        }
        _ => s.parse::<f64>().map_err(|_| Invalid)?,
    };
    if !(1.0..=25.0).contains(&n) || n.fract() != 0.0 {
        return Err(Invalid);
    }
    Ok(n as usize)
}
struct Snapshot {
    binding: String,
    id: String,
    rows: Box<[u8]>,
    truncated: bool,
    expires: i64,
    deadline: Instant,
}
impl Snapshot {
    fn read(&self, start: usize, count: usize) -> Result<V> {
        let rows: Vec<V> = serde_json::from_slice(&self.rows).map_err(|_| Unavailable)?;
        if start > rows.len() {
            return Err(Invalid);
        }
        let end = rows.len().min(start + count);
        let next = (end < rows.len()).then(|| format!("{}:{end}:{}", self.id, self.expires));
        let exp = DateTime::from_timestamp_millis(self.expires)
            .ok_or(Unavailable)?
            .to_rfc3339_opts(SecondsFormat::Millis, true);
        let revision = format!("projection-{}", self.id);
        Ok(
            json!({"snapshotId":revision,"sourceRevision":revision,"rows":rows[start..end],"nextCursor":next,"expiresAt":exp,"truncated":self.truncated}),
        )
    }
}

pub struct Pages {
    owner: [u8; 16],
    snapshots: VecDeque<Snapshot>,
}
impl Pages {
    pub fn new() -> anyhow::Result<Self> {
        let mut owner = [0; 16];
        getrandom::fill(&mut owner).map_err(|_| anyhow::anyhow!("owner entropy"))?;
        Ok(Self {
            owner,
            snapshots: VecDeque::new(),
        })
    }
    /// Caller verifies current custody and the entire closed lifecycle chain on every read.
    pub fn page(
        &mut self,
        target: &str,
        actor: [u8; 32],
        admin: bool,
        catalog: &str,
        mut events: Vec<V>,
    ) -> Result<V> {
        if !claimed(target) {
            return Err(Invalid);
        }
        let now = Utc::now().timestamp_millis();
        let tick = Instant::now();
        self.snapshots
            .retain(|s| s.expires > now && s.deadline > tick);
        let mut args = Vec::new();
        let mut cursor = None;
        for (key, val) in
            form_urlencoded::parse(target.split_once('?').map_or("", |x| x.1).as_bytes())
        {
            if key == "cursor" {
                if cursor.replace(val).is_some() {
                    return Err(Invalid);
                }
            } else if !matches!(
                &*key,
                "action" | "status" | "filter" | "serviceId" | "limit"
            ) || args.iter().any(|(k, _)| k == &key)
            {
                return Err(Invalid);
            } else {
                args.push((key, val));
            }
        }
        let field = |name: &str| {
            args.iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_ref())
        };
        let count = limit(field("limit").unwrap_or("25"))?;
        let status = field("status").unwrap_or("all");
        if !matches!(status, "all" | "success" | "failure" | "denied" | "skipped") {
            return Err(Invalid);
        }
        let binding = digest(&("audit", self.owner, actor, admin, catalog, &args));
        if let Some(c) = cursor.filter(|v| !v.is_empty()) {
            let mut parts = c.split(':');
            let (Some(id), Some(start), Some(exp), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                return Err(Invalid);
            };
            if id.len() != 64
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                || [start, exp]
                    .iter()
                    .any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()))
            {
                return Err(Invalid);
            }
            let snap = self
                .snapshots
                .iter()
                .find(|s| s.binding == binding && s.id == id && Some(s.expires) == exp.parse().ok())
                .ok_or(Stale)?;
            return snap.read(start.parse().map_err(|_| Invalid)?, count);
        }
        events.sort_by(|a, b| {
            b["timestamp"]
                .as_str()
                .cmp(&a["timestamp"].as_str())
                .then_with(|| b["sequence"].as_u64().cmp(&a["sequence"].as_u64()))
        });
        let truncated = events.len() > 500;
        let mut rows = Vec::new();
        for e in events.into_iter().take(500) {
            if e["chainStatus"] != "verified"
                || e["actor"] != "native-owner"
                || !matches!(
                    e["action"].as_str(),
                    Some(
                        "start"
                            | "stop"
                            | "restart"
                            | "configure"
                            | "install"
                            | "update"
                            | "service.stdin.write"
                    )
                )
                || !matches!(e["outcome"].as_str(), Some("success" | "failure"))
            {
                return Err(Unavailable);
            }
            if (status != "all" && e["outcome"] != status)
                || ["action", "serviceId"]
                    .iter()
                    .any(|k| field(k).is_some_and(|v| !v.is_empty() && e[*k] != v))
            {
                continue;
            }
            let summary = format!(
                "{} {}",
                e["action"].as_str().ok_or(Unavailable)?,
                e["outcome"].as_str().ok_or(Unavailable)?
            );
            if e["summary"] != summary {
                return Err(Unavailable);
            }
            rows.push(json!({"rowId":e["id"],"serviceId":e["serviceId"],"actor":"native-owner","action":e["action"],"status":e["outcome"],"time":e["timestamp"],"summary":summary,"integrity":"verified"}))
        }
        let id = digest(&(&binding, truncated, &rows));
        if let Some(s) = self.snapshots.iter().find(|s| s.id == id) {
            return s.read(0, count);
        }
        let rows = serde_json::to_vec(&rows)
            .map_err(|_| Unavailable)?
            .into_boxed_slice();
        if rows.len() > 1024 * 1024 {
            return Err(Unavailable);
        }
        while self.snapshots.len() >= 128
            || self.snapshots.iter().map(|s| s.rows.len()).sum::<usize>() + rows.len()
                > 4 * 1024 * 1024
        {
            self.snapshots.pop_front();
        }
        self.snapshots.push_back(Snapshot {
            binding,
            id,
            rows,
            truncated,
            expires: now + 60000,
            deadline: tick + Duration::from_secs(60),
        });
        self.snapshots.back().ok_or(Unavailable)?.read(0, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROUTE: &str = "/api/operator/v2/audit";
    fn events(n: usize) -> Vec<V> {
        (1..=n).map(|i|json!({"id":format!("native-effect-{i}"),"sequence":i,"serviceId":"demo","actor":"native-owner","timestamp":"2026-01-01T00:00:00Z","action":"start","outcome":"success","summary":"start success","chainStatus":"verified","metadata":{"irrelevant":"PRIVATE"}})).collect()
    }
    #[test]
    fn page_protects_old_rows_and_ownership() {
        let mut p = Pages::new().unwrap();
        let uri = format!("{ROUTE}?limit=1");
        let first = p.page(&uri, [7; 32], true, "cat", events(3)).unwrap();
        assert_eq!(first["rows"][0]["rowId"], "native-effect-3");
        assert!(!first.to_string().contains("PRIVATE"));
        let next = format!("{uri}&cursor={}", first["nextCursor"].as_str().unwrap());
        let second = p.page(&next, [7; 32], true, "cat", events(5)).unwrap();
        assert_eq!(second["rows"][0]["rowId"], "native-effect-2");
        for (actor, admin, catalog) in [(8, true, "cat"), (7, false, "cat"), (7, true, "new")] {
            assert_eq!(
                p.page(&next, [actor; 32], admin, catalog, events(3)),
                Err(Stale)
            );
        }
        assert_eq!(
            p.page(&format!("{next}&filter=x"), [7; 32], true, "cat", events(3)),
            Err(Stale)
        );
        p.snapshots[0].deadline = Instant::now();
        assert_eq!(p.page(&next, [7; 32], true, "cat", events(3)), Err(Stale));
    }
    #[test]
    fn truncates_before_selection_and_rejects_bad_inputs() {
        let mut p = Pages::new().unwrap();
        let mut rows = events(501);
        rows[0]["serviceId"] = json!("first");
        let out = p
            .page(
                &format!("{ROUTE}?serviceId=first"),
                [0; 32],
                false,
                "cat",
                rows,
            )
            .unwrap();
        assert_eq!(out["truncated"], true);
        assert_eq!(out["rows"], json!([]));
        for bad in [
            "limit=0",
            "limit=0x%2B1",
            "limit=26",
            "limit=1.1",
            "status=",
            "status=x",
            "limit=1&limit=1",
            "unknown=x",
            "cursor=bad",
            "cursor=&cursor=",
        ] {
            assert_eq!(
                p.page(&format!("{ROUTE}?{bad}"), [0; 32], false, "cat", events(1)),
                Err(Invalid)
            );
        }
        for key in ["summary", "chainStatus", "actor", "action", "outcome"] {
            let mut rows = events(1);
            rows[0][key] = json!("PRIVATE");
            assert_eq!(p.page(ROUTE, [0; 32], false, "cat", rows), Err(Unavailable));
        }
    }
    #[test]
    fn continuation_ends_and_rejects_offsets_without_refreshing_expiry() {
        let mut p = Pages::new().unwrap();
        let uri = format!("{ROUTE}?limit=2");
        let first = p.page(&uri, [7; 32], true, "cat", events(3)).unwrap();
        let expires = p.snapshots[0].expires;
        let next = format!("{uri}&cursor={}", first["nextCursor"].as_str().unwrap());
        let last = p.page(&next, [7; 32], true, "cat", events(5)).unwrap();
        assert_eq!(last["rows"].as_array().unwrap().len(), 1);
        assert_eq!(last["rows"][0]["rowId"], "native-effect-1");
        assert!(last["nextCursor"].is_null());
        assert_eq!(last["expiresAt"], first["expiresAt"]);
        assert_eq!(p.snapshots[0].expires, expires);
        let id = &p.snapshots[0].id;
        let beyond = format!("{uri}&cursor={id}:4:{expires}");
        assert_eq!(
            p.page(&beyond, [7; 32], true, "cat", events(3)),
            Err(Invalid)
        );
        let fresh = p.page(&uri, [7; 32], true, "cat", events(5)).unwrap();
        assert_eq!(fresh["rows"][0]["rowId"], "native-effect-5");
        assert_ne!(fresh["snapshotId"], first["snapshotId"]);
    }
    #[test]
    fn wall_clock_expiry_and_owner_restart_make_continuations_stale() {
        let mut p = Pages::new().unwrap();
        let uri = format!("{ROUTE}?limit=1");
        let first = p.page(&uri, [7; 32], true, "cat", events(2)).unwrap();
        let next = format!("{uri}&cursor={}", first["nextCursor"].as_str().unwrap());
        let mut restarted = Pages::new().unwrap();
        assert_eq!(
            restarted.page(&next, [7; 32], true, "cat", events(2)),
            Err(Stale)
        );
        // Exercise wall-clock expiry independently of the monotonic deadline.
        p.snapshots[0].expires = Utc::now().timestamp_millis() - 1;
        assert!(p.snapshots[0].deadline > Instant::now());
        assert_eq!(p.page(&next, [7; 32], true, "cat", events(2)), Err(Stale));
        assert!(p.snapshots.is_empty());
    }
    #[test]
    fn eviction_and_numeric_grammar() {
        let mut p = Pages::new().unwrap();
        let mut old = String::new();
        for i in 0..129 {
            let target = format!("{ROUTE}?limit=%EF%BB%BF0b1&filter={i}");
            let out = p.page(&target, [0; 32], false, "cat", events(2)).unwrap();
            if i == 0 {
                old = format!("{target}&cursor={}", out["nextCursor"].as_str().unwrap());
            }
        }
        assert_eq!(p.snapshots.len(), 128);
        assert_eq!(p.page(&old, [0; 32], false, "cat", events(2)), Err(Stale));
    }
}
