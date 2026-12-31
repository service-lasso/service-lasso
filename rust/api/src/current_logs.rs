//! Bounded current-run projections. Search only the redacted representation.
use lasso_process::output::{Stream, Window};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const INFO: &str = "/api/services/log-info";
pub const READ: &str = "/api/logs/read";
pub const SEARCH: &str = "/api/logs/search";

pub fn endpoint(target: &str) -> Option<&str> {
    let path = target.split('?').next()?;
    matches!(path, INFO | READ | SEARCH).then_some(path)
}

pub fn policy(q: &super::Query) -> super::Decision {
    if q.method != "GET" || !matches!(q.target.as_str(), INFO | READ | SEARCH) {
        q.reject(400, "invalid_request")
    } else if q.role == super::Role::Admin || (q.role == super::Role::Observer && q.target == INFO)
    {
        q.response(200, json!({"currentLog":true}))
    } else {
        q.reject(403, "permission_denied")
    }
}

pub struct Selection {
    pub service: String,
    pub path: &'static str,
    stream: &'static str,
    cursor: Option<usize>,
    limit: usize,
    query: Option<String>,
}

pub fn parse(target: &str) -> Option<Selection> {
    let (path, params) = target.split_once('?')?;
    let path = match path {
        INFO => INFO,
        READ => READ,
        SEARCH => SEARCH,
        _ => return None,
    };
    let mut fields = BTreeMap::new();
    for (k, v) in form_urlencoded::parse(params.as_bytes()) {
        if fields.insert(k.into_owned(), v.into_owned()).is_some() {
            return None;
        }
    }
    let service = fields.remove("service")?;
    if service.is_empty() || service.len() > 256 || service.contains(['/', '\\', '\0']) {
        return None;
    }
    let kind = fields.remove("type");
    let source = if path == SEARCH {
        None
    } else {
        fields.remove("source")
    };
    let stream = match source.or(kind).as_deref().unwrap_or("default") {
        "default" | "combined" => "default",
        "stdout" => "stdout",
        "stderr" => "stderr",
        _ => return None,
    };
    let mut cursor = None;
    let mut limit = 100;
    if path != INFO {
        if let Some(c) = fields.remove("cursor").or_else(|| {
            if path == READ {
                fields.remove("before")
            } else {
                None
            }
        }) {
            cursor = Some(c.parse::<i64>().ok()?.max(0).try_into().ok()?);
        }
        let (default, max) = if path == SEARCH {
            (50, 100)
        } else {
            (100, 500)
        };
        limit = match fields.remove("limit") {
            Some(v) => v.parse::<i64>().ok()?.clamp(1, max) as usize,
            None => default,
        };
    }
    let query = if path == SEARCH {
        if !matches!(
            fields.remove("includeArchives").as_deref(),
            None | Some("false" | "0")
        ) {
            return None;
        }
        let q = fields.remove("q").or_else(|| fields.remove("query"))?;
        let value = q.trim_matches(lasso_operator_logs::js_whitespace);
        if value.is_empty()
            || value.chars().any(char::is_control)
            || value.encode_utf16().count() > 200
        {
            return None;
        }
        Some(value.to_owned())
    } else {
        None
    };
    fields.is_empty().then_some(Selection {
        service,
        path,
        stream,
        cursor,
        limit,
        query,
    })
}

fn complete(w: &Window) -> bool {
    w.dropped == 0
        && w.counts
            .as_ref()
            .is_some_and(|c| c.stdout.complete && c.stderr.complete)
}
fn source(window: Option<&Window>, stream: &str) -> V {
    let available = window.is_some_and(complete);
    let combined = stream == "default";
    json!({"kind":"current","stream":if combined{"combined"}else{stream},
        "runId":window.map_or_else(||"current".to_string(),|w| format!("{:x}",Sha256::digest(w.source.as_bytes()))),"path":stream,
        "available":available,"id":stream,"label":if combined{"Combined runtime log"}else{stream},
        "origin":"builtin","type":"stream","status":if available{"available"}else{"missing"},"tail":true})
}

fn bounded(text: &str, service: &str, workspace: Option<&str>) -> (String, bool) {
    let (text, truncated) = lasso_operator_logs::redact_line(text, service, workspace);
    truncate(text, truncated)
}
fn truncate(mut text: String, mut truncated: bool) -> (String, bool) {
    let mut units = 0;
    for (at, c) in text.char_indices() {
        units += c.len_utf16();
        if units > 2000 {
            text.truncate(at);
            truncated = true;
            break;
        }
    }
    (text, truncated)
}

impl Selection {
    pub fn project(
        &self,
        window: Option<&Window>,
        service_root: &str,
        workspace: Option<&str>,
        stdin: V,
    ) -> (u16, V) {
        let kind = self.stream;
        let stream = source(window, kind);
        if self.path == INFO {
            let types = ["default", "stdout", "stderr"];
            let sources: Vec<_> = types.iter().map(|s| source(window, s)).collect();
            return (
                200,
                json!({"serviceId":self.service,"type":kind,"path":kind,"available":stream["available"],
                "availableTypes":if stream["available"]==true{json!(types)}else{json!([])},"sources":sources,
                "stdin":stdin,"capabilities":{"stdin":stdin}}),
            );
        }
        if window.is_some_and(|w| !complete(w)) {
            return (410, json!({"error":"log_window_expired"}));
        }
        let events = window
            .into_iter()
            .flat_map(|w| w.events.iter())
            .filter(|e| match e.stream {
                Stream::Stdout => kind != "stderr",
                Stream::Stderr => kind != "stdout",
            });
        let entries:Vec<_>=events.enumerate().map(|(i,event)| {
            let (message,short)=bounded(&event.text,service_root,workspace);
            let (text,cut)=if kind=="default" {
                truncate(json!({"level":event.stream,"message":message}).to_string(),false)
            }else{(message.clone(),false)};
            json!({"source":{"kind":"current","path":kind,"lineNumber":i+1},"stream":event.stream,
                "message":message,"text":text,"truncated":short||cut})
        }).collect();
        let total = entries.len();
        if let Some(query) = &self.query {
            let (safe, changed) = bounded(query, service_root, workspace);
            if changed || &safe != query {
                return (400, json!({"error":"invalid_request"}));
            }
            let needle = safe.to_lowercase();
            let cursor = self.cursor.unwrap_or(0).min(total);
            let mut next = cursor;
            let mut matches = Vec::new();
            while next < total && matches.len() < self.limit {
                let entry = &entries[next];
                if ["message", "text"].iter().any(|&field| {
                    entry[field]
                        .as_str()
                        .is_some_and(|s| s.to_lowercase().contains(&needle))
                }) {
                    matches.push(entry);
                }
                next += 1;
            }
            return (
                200,
                json!({"serviceId":self.service,"type":kind,"path":kind,"query":safe,
                "includeArchives":false,"limit":self.limit,"cursor":cursor.to_string(),
                "nextCursor":(next<total).then(||next.to_string()),"hasMore":next<total,
                "totalScanned":next-cursor,"matches":matches}),
            );
        }
        let end = self.cursor.unwrap_or(total).min(total);
        let start = end.saturating_sub(self.limit);
        let page = &entries[start..end];
        let lines: Vec<_> = page.iter().map(|e| &e["text"]).collect();
        (
            200,
            json!({"serviceId":self.service,"type":kind,"path":kind,"available":stream["available"],
            "source":stream,"totalLines":total,"start":start,"end":end,"hasMore":start>0,
            "nextBefore":start,"cursor":end.to_string(),"nextCursor":(start>0).then(||start.to_string()),
            "limit":self.limit,"entries":page,"lines":lines}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lasso_process::output::Capture;
    fn read(target: &str, w: &Window) -> (u16, V) {
        parse(target).unwrap().project(
            Some(w),
            "/private/service",
            Some("/private"),
            json!({"enabled":false}),
        )
    }
    #[test]
    fn policy_allows_only_admin_reads_and_observer_info() {
        let mut q = crate::Query {
            epoch: 1,
            revision: 1,
            request_id: "test".into(),
            role: crate::Role::Admin,
            method: "GET".into(),
            target: READ.into(),
            body: V::Null,
            services: vec![],
            audit: vec![],
            digest: "test".into(),
            binding: "test".into(),
        };
        assert_eq!(q.decide().unwrap().status, 200);
        q.role = crate::Role::Observer;
        assert_eq!(q.decide().unwrap().status, 403);
        q.target = INFO.into();
        assert_eq!(q.decide().unwrap().status, 200);
        q.role = crate::Role::LogReader;
        assert_eq!(q.decide().unwrap().status, 403);
        q.role = crate::Role::Admin;
        q.method = "POST".into();
        assert_eq!(q.decide().unwrap().status, 400);
    }
    #[test]
    fn stream_cursor_and_private_source() {
        let mut cap = Capture::new();
        cap.append(Stream::Stdout, b"Alpha one\n");
        cap.append(Stream::Stderr, b"alert\n");
        cap.append(Stream::Stdout, b"alpha two\n");
        let w = cap.snapshot();
        let (_, page) = read("/api/logs/read?service=a&limit=2", &w);
        assert!(!page.to_string().contains(&w.source));
        assert_eq!(page["entries"][0]["message"], "alert");
        assert_eq!(page["entries"][1]["message"], "alpha two");
        assert_eq!(page["entries"][0]["source"]["lineNumber"], 2);
        assert_eq!(page["nextCursor"], "1");
        assert_eq!(
            read("/api/logs/read?service=a&cursor=1", &w).1["entries"][0]["message"],
            "Alpha one"
        );
        let (_, err) = read("/api/logs/read?service=a&source=stderr", &w);
        assert_eq!(err["totalLines"], 1);
        assert_eq!(err["entries"][0]["stream"], "stderr");
        assert!(parse("/api/logs/search?service=a&q=%EF%BB%BF").is_none());
        assert_eq!(
            read("/api/logs/search?service=a&q=%EF%BB%BFalpha%EF%BB%BF", &w).1["matches"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let (_, first) = read("/api/logs/search?service=a&q=ALPHA&limit=1", &w);
        assert_eq!(first["nextCursor"], "1");
        let (_, last) = read("/api/logs/search?service=a&query=alpha&cursor=1", &w);
        assert_eq!(last["matches"][0]["source"]["lineNumber"], 3);
        assert_eq!(last["totalScanned"], 2);
        assert!(last["nextCursor"].is_null());
    }
    #[test]
    fn suppress_private_text_and_refuse_gaps() {
        let mut cap = Capture::new();
        cap.append(Stream::Stdout, b"/private/service/x token=forbidden\n");
        let w = cap.snapshot();
        let (_, page) = read("/api/logs/read?service=a", &w);
        assert!(!page.to_string().contains("forbidden"));
        assert!(!page.to_string().contains("/private"));
        assert_eq!(
            read("/api/logs/search?service=a&q=forbidden", &w).1["matches"],
            json!([])
        );
        assert_eq!(
            read("/api/logs/search?service=a&q=token%3Dforbidden", &w).0,
            400
        );
        cap.invalidate_counts();
        assert_eq!(read("/api/logs/read?service=a", &cap.snapshot()).0, 410);
        let mut full = Capture::new();
        full.append(Stream::Stdout, &b"line\n".repeat(257));
        assert_eq!(
            read("/api/logs/search?service=a&q=line", &full.snapshot()).0,
            410
        );
        assert_eq!(
            read("/api/services/log-info?service=a", &full.snapshot()).1["available"],
            false
        );
    }
    #[test]
    fn reject_ambiguous_or_unsupported_requests() {
        for suffix in [
            "service=a&service=b",
            "service=..%2Fa",
            "service=a&type=file",
            "service=a&cursor=1&before=2",
            "service=a&path=x",
            "service=a&cursor=x",
        ] {
            assert!(parse(&format!("{READ}?{suffix}")).is_none());
        }
        for suffix in [
            "q=a&includeArchives=true",
            "q=%20",
            "q=a%00b",
            "q=a&query=b",
        ] {
            assert!(parse(&format!("{SEARCH}?service=a&{suffix}")).is_none());
        }
        assert!(parse(&format!("{SEARCH}?service=a&q={}", "😀".repeat(101))).is_none());
    }
}
