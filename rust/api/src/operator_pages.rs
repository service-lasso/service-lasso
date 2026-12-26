//! Freeze public rows for each short-lived operator traversal. The cursor
//! carries no local filesystem identity or artifact receipt.
use super::*;
use std::collections::VecDeque;
struct Snapshot {
    route: String,
    owner: String,
    epoch: u64,
    revision: String,
    rows: Box<[u8]>,
    expires: String,
    deadline: Instant,
}
#[derive(Default)]
pub(super) struct Pages(VecDeque<Snapshot>);
impl Pages {
    pub(super) fn page(
        &mut self,
        q: &Query,
        project: impl FnOnce() -> Option<Vec<V>>,
    ) -> Result<Reply> {
        let route = q.target.split('?').next().unwrap_or_default();
        let mut cursor = None;
        let mut size = None;
        for (name, value) in
            form_urlencoded::parse(q.target.split_once('?').map_or("", |(_, v)| v).as_bytes())
        {
            match name.as_ref() {
                "limit" if size.is_none() => {
                    let Some(n) = value.parse::<usize>().ok().filter(|n| (1..=25).contains(n))
                    else {
                        return Ok(reject(400, "invalid_request"));
                    };
                    size = Some(n);
                }
                "cursor" if cursor.is_none() => cursor = Some(value),
                _ => return Ok(reject(400, "invalid_request")),
            }
        }
        self.0
            .retain(|s| s.deadline > Instant::now() && s.epoch == q.epoch);
        let (snapshot, start) = if let Some(value) = cursor {
            let mut parts = value.split(':');
            let (Some(hash), Some(offset), Some(expiry), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                return Ok(reject(400, "invalid_request"));
            };
            let (Ok(start), Ok(ms)) = (offset.parse::<usize>(), expiry.parse::<i64>()) else {
                return Ok(reject(400, "invalid_request"));
            };
            if !hex(hash, 64) {
                return Ok(reject(400, "invalid_request"));
            }
            let Some(snapshot) = self.0.iter().find(|s| {
                s.route == route
                    && s.owner == q.binding
                    && s.revision == hash
                    && chrono::DateTime::parse_from_rfc3339(&s.expires)
                        .is_ok_and(|t| t.timestamp_millis() == ms)
            }) else {
                return Ok(reject(409, "binding_stale"));
            };
            (snapshot, start)
        } else {
            let Some(projected) = project() else {
                return Ok(reject(503, "source_unavailable"));
            };
            let rows = serde_json::to_vec(&projected)?.into_boxed_slice();
            const MAX: usize = 4 * 1024 * 1024;
            if rows.len() > MAX {
                return Ok(reject(503, "source_unavailable"));
            }
            let revision = format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&(
                    route,
                    &q.binding,
                    q.epoch,
                    &q.digest,
                    Sha256::digest(&rows).as_slice()
                ))?)
            );
            if !self.0.iter().any(|s| s.revision == revision) {
                while self.0.len() >= 128
                    || self.0.iter().map(|s| s.rows.len()).sum::<usize>() + rows.len() > MAX
                {
                    self.0.pop_front();
                }
                self.0.push_back(Snapshot {
                    route: route.into(),
                    owner: q.binding.clone(),
                    epoch: q.epoch,
                    revision: revision.clone(),
                    rows,
                    expires: stamp(60),
                    deadline: Instant::now() + Duration::from_secs(60),
                });
            }
            (self.0.iter().find(|s| s.revision == revision).unwrap(), 0)
        };
        let rows: Vec<V> = serde_json::from_slice(&snapshot.rows)?;
        if start > rows.len() {
            return Ok(reject(400, "invalid_request"));
        }
        let end = rows.len().min(start + size.unwrap_or(25));
        let expires = chrono::DateTime::parse_from_rfc3339(&snapshot.expires)?.timestamp_millis();
        let next = (end < rows.len()).then(|| format!("{}:{end}:{expires}", snapshot.revision));
        let revision = format!("projection-{}", snapshot.revision);
        Ok(envelope(
            q,
            json!({"snapshotId":revision,"sourceRevision":revision,"rows":rows[start..end],"nextCursor":next,"expiresAt":snapshot.expires,"truncated":false}),
        ))
    }
}

pub(super) fn installed(rt: &Runtime, q: &Query) -> Option<Vec<V>> {
    let label = |v: &V| v.as_str().map(|s| s.chars().take(128).collect::<String>());
    q.services.iter().map(|s| {
        let id=s["id"].as_str()?;
        let state=&s["lifecycle"];
        let version=if state["installed"]==true {
            rt.installed_release_tag(id).map(|tag|super::super::display(&json!(tag),""))
        } else {None};
        Some(json!({"rowId":id,"serviceId":id,"name":label(&s["name"]),"role":s["role"],
            "declaredVersion":label(&s["version"]),"installedVersion":version,
            "installed":state["installed"],"configured":state["configured"],"running":state["running"]}))
    }).collect()
}
