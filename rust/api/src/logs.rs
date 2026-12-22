//! Build the operator projection on the custody side of the private pipe.
use super::{Query, Reply, Runtime, envelope, reject};
use chrono::{DateTime, SecondsFormat, Utc};
use lasso_operator_logs::{CapturedWindow, Selection, build_page};
use serde_json::json;

pub(super) fn read(rt: &mut Runtime, q: &Query, id: &str) -> Reply {
    let unavailable = || reject(503, "source_unavailable");
    let root = rt.inventory.root.join(id);
    let workspace = rt.workspace_root().to_owned();
    let (Some(service_root), Some(workspace_root)) = (root.to_str(), workspace.to_str()) else {
        return unavailable();
    };
    let canonical = rt.physical_root().to_owned();
    let Some(physical) = canonical.to_str() else {
        return unavailable();
    };
    let query = q.target.split_once('?').map_or("", |(_, params)| params);
    let pairs: Vec<_> = form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    let mut selection = Selection {
        service_id: id,
        run_id: None,
        generation_id: &q.digest,
        service_root,
        workspace_root: Some(workspace_root),
        query: &pairs,
        now_ms: Utc::now().timestamp_millis(),
    };
    // Exercise the projection's own selection parser before consulting custody.
    // A cursor can only be matched after obtaining the actual source.
    let empty = CapturedWindow {
        bytes: &[],
        file_size: 0,
        offset: 0,
        source_identity: "",
    };
    if let Err(error) = build_page(&selection, &empty)
        && error.status != 410
    {
        return reject(error.status, error.code);
    }
    let Some(window) = rt.private_output(id).ok().and_then(|s| s.output) else {
        return unavailable();
    };
    selection.run_id = Some(&window.source);
    let mut bytes = Vec::new();
    for event in window.events {
        let Some(time) = i64::try_from(event.observed_ms)
            .ok()
            .and_then(DateTime::<Utc>::from_timestamp_millis)
        else {
            return unavailable();
        };
        let message = redact_aliases(event.text, physical, "[WORKSPACE_ROOT]");
        let message = redact_aliases(message, service_root, "[SERVICE_ROOT]");
        let record = json!({"capturedAt":time.to_rfc3339_opts(SecondsFormat::Millis,true),"level":event.stream,"message":message,"sequence":event.sequence});
        if serde_json::to_writer(&mut bytes, &record).is_err() {
            return unavailable();
        }
        bytes.push(b'\n');
    }
    // This is a complete bounded window. Custody already suppresses partial
    // lines and multiline private material before it evicts earlier records.
    let captured = CapturedWindow {
        bytes: &bytes,
        file_size: bytes.len() as u64,
        offset: 0,
        source_identity: &window.source,
    };
    match build_page(&selection, &captured) {
        Ok(mut page) => {
            page.truncated |= window.dropped > 0;
            envelope(q, json!(page))
        }
        Err(e) => reject(e.status, e.code),
    }
}

fn redact_aliases(mut text: String, physical: &str, label: &str) -> String {
    for path in [physical, physical.strip_prefix(r"\\?\").unwrap_or(physical)] {
        text = text
            .replace(path, label)
            .replace(&path.replace('\\', "/"), label);
    }
    text
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_paths_and_windows_aliases() {
        let root = r"\\?\C:\work";
        for path in [root, r"C:\work", "C:/work"] {
            assert_eq!(
                redact_aliases(format!("path {path}"), root, "[ROOT]"),
                "path [ROOT]"
            );
        }
    }
}
