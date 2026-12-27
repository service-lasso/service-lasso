//! Bounded, path-free operator log projection. SPEC-2202 R5 / #2215.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, SecondsFormat, Utc};
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::{LazyLock, Mutex};
pub const MAX_WINDOW_BYTES: usize = 1024 * 1024;
#[derive(Debug)]
pub struct Selection<'a> {
    pub service_id: &'a str,
    pub run_id: Option<&'a str>,
    pub generation_id: &'a str,
    pub service_root: &'a str,
    pub workspace_root: Option<&'a str>,
    pub query: &'a [(String, String)],
    pub now_ms: i64,
}
/// A tail of the combined timestamped JSONL capture, not bare process output.
pub struct CapturedWindow<'a> {
    pub bytes: &'a [u8],
    pub file_size: u64,
    pub offset: u64,
    pub source_identity: &'a str,
}
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub row_id: String,
    pub service_id: String,
    pub stream: String,
    pub run_id: String,
    pub time: String,
    pub text: String,
    pub truncated: bool,
}
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub snapshot_id: String,
    pub source_revision: String,
    pub rows: Vec<Row>,
    pub next_cursor: Option<String>,
    pub expires_at: String,
    pub truncated: bool,
}
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct LogError {
    pub code: &'static str,
    pub status: u16,
    pub message: &'static str,
}
fn invalid() -> LogError {
    LogError {
        code: "invalid_request",
        status: 400,
        message: "Invalid operator log selection.",
    }
}
fn unavailable() -> LogError {
    LogError {
        code: "source_unavailable",
        status: 503,
        message: "These logs have no captured event times. New runtime output will appear here.",
    }
}
fn expired() -> LogError {
    LogError {
        code: "snapshot_expired",
        status: 410,
        message: "Log output changed. Refresh the log view.",
    }
}
fn digest(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes.as_ref()))
}
fn regex(pattern: &str) -> Regex {
    static CACHE: LazyLock<Mutex<std::collections::HashMap<String, Regex>>> =
        LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));
    let mut cache = CACHE.lock().expect("regex cache");
    cache
        .entry(pattern.to_owned())
        .or_insert_with(|| Regex::new(pattern).expect("constant pattern"))
        .clone()
}
fn replace(text: &str, pattern: &str, replacement: &str) -> String {
    regex(pattern).replace_all(text, replacement).into_owned()
}
// ECMAScript String.trim whitespace, used by the reference captured-record reader.
pub fn js_whitespace(c: char) -> bool {
    matches!(c, '\u{0009}'..='\u{000d}' | ' ' | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}
/// Redact one complete line after custody has suppressed multiline private material.
pub fn redact_line(text: &str, service_root: &str, workspace_root: Option<&str>) -> (String, bool) {
    let mut text = replace(text, "\u{1b}\\[[0-?]*[ -/]*[@-~]", "");
    text.retain(|c| !c.is_control());
    if text.contains("PRIVATE KEY-----") {
        return ("[REDACTED]".into(), false);
    }

    for pattern in [
        r"(?i:Bearer)\s*[A-Za-z0-9._~+/-]+=*",
        r"https?://[^\s/:]+:[^\s/@]{6,}@",
        r"AKIA[0-9A-Z]{16}",
        r"gh[pousr]_[A-Za-z0-9_]{20,}",
        r"(?s)-----BEGIN [A-Z ]*PRIVATE KEY-----.*?-----END [A-Z ]*PRIVATE KEY-----",
        r"SERVICE_LASSO_FAKE_SECRET_SENTINEL_[A-Z_]+_DO_NOT_USE",
    ] {
        text = replace(&text, pattern, "[REDACTED]");
    }
    if !service_root.is_empty() {
        text = text
            .replace(service_root, "[SERVICE_ROOT]")
            .replace(&service_root.replace('\\', "/"), "[SERVICE_ROOT]");
    }
    text = replace(
        &text,
        r"(?i)((?:token|password|secret|api[_-]?key)\s*[=:]\s*)[^\s,;]+",
        "${1}[REDACTED]",
    );
    if let Some(root) = workspace_root.filter(|root| !root.is_empty()) {
        text = text
            .replace(root, "[WORKSPACE_ROOT]")
            .replace(&root.replace('\\', "/"), "[WORKSPACE_ROOT]");
    }
    let mut end = text.len().min(4096);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_owned(), end < text.len())
}
fn iso(ms: i64) -> Result<String, LogError> {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|d| d.to_rfc3339_opts(SecondsFormat::Millis, true))
        .ok_or_else(invalid)
}
/// Builds a page from captured records. No filesystem or process authority.
pub fn build_page(s: &Selection<'_>, capture: &CapturedWindow<'_>) -> Result<Page, LogError> {
    let mut stream = "combined";
    let mut search = "";
    let mut limit_text = "25";
    let mut cursor = "";
    let mut seen = std::collections::HashSet::new();
    for (k, v) in s.query {
        if !seen.insert(k) {
            return Err(invalid());
        }
        match k.as_str() {
            "stream" => stream = v,
            "search" => search = v,
            "limit" => limit_text = v,
            "cursor" => cursor = v,
            _ => return Err(invalid()),
        }
    }
    if stream == "declared" {
        return Err(LogError {
            code: "unsupported_capability",
            status: 409,
            message: "Declared log sources are not supported by this view.",
        });
    }
    if !["combined", "stdout", "stderr"].contains(&stream)
        || search.len() > 256
        || search.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}')
        || !regex(r"^[1-9][0-9]?$").is_match(limit_text)
    {
        return Err(invalid());
    }
    let limit: usize = limit_text.parse().map_err(|_| invalid())?;
    if limit > 50 {
        return Err(invalid());
    }
    if capture.bytes.len() > MAX_WINDOW_BYTES
        || capture.offset > capture.file_size
        || capture.bytes.len() as u64 > capture.file_size - capture.offset
        || capture.offset != capture.file_size.saturating_sub(MAX_WINDOW_BYTES as u64)
    {
        return Err(invalid());
    }
    if capture.offset > 0 {
        return Err(unavailable());
    }
    let selected_run = s.run_id.unwrap_or("current");
    let run_identity = format!(
        "log-run-{}",
        &digest(format!("{}:{}", s.generation_id, selected_run))[..32]
    );
    let revision_input = json!({"serviceId":s.service_id,"generationId":s.generation_id,"selectedRun":selected_run,"sourceIdentity":capture.source_identity,"fileSize":capture.file_size,"bytes":digest(capture.bytes),"stream":stream,"search":search});
    let revision = format!(
        "log-source-{}",
        &digest(serde_json::to_vec(&revision_input).unwrap())[..40]
    );
    let mut end = None;
    let mut expires = s.now_ms.checked_add(60000).ok_or_else(invalid)?;
    if !cursor.is_empty() {
        if cursor.len() > 128 || !regex(r"^[A-Za-z0-9_-]+$").is_match(cursor) {
            return Err(invalid());
        }
        let bytes = URL_SAFE_NO_PAD.decode(cursor).map_err(|_| invalid())?;
        let parts: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let p = parts
            .as_array()
            .filter(|p| p.len() == 3)
            .ok_or_else(invalid)?;
        let index = p[1]
            .as_u64()
            .filter(|n| *n <= 9_007_199_254_740_991)
            .ok_or_else(invalid)?;
        let expiry = p[2]
            .as_i64()
            .filter(|n| {
                (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(n) && *n <= expires
            })
            .ok_or_else(invalid)?;
        if p[0].as_str() != Some(&revision) || expiry <= s.now_ms {
            return Err(expired());
        }
        end = Some(usize::try_from(index).map_err(|_| invalid())?);
        expires = expiry;
    }
    let mut partial = capture.offset > 0;
    let mut skipped = false;
    let mut count = 0;
    let mut rows = Vec::new();
    let decoded = String::from_utf8_lossy(capture.bytes);
    let mut text = decoded.as_ref();
    if capture.offset > 0 {
        text = text.find('\n').map(|i| &text[i + 1..]).unwrap_or("");
    }
    let complete = text.rfind('\n');
    if !text.is_empty() && complete.map(|i| i + 1) != Some(text.len()) {
        partial = true;
    }
    text = complete.map(|i| &text[..i]).unwrap_or("");
    let time_pattern = regex(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:[0-5][0-9]\.\d{3}Z$");
    let mut private_blocks = [false; 2];
    for (index, line) in text.split('\n').enumerate() {
        if line.trim_matches(js_whitespace).is_empty() {
            continue;
        }
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            skipped = true;
            continue;
        };
        let (Some(time), Some(level), Some(message)) = (
            record["capturedAt"].as_str(),
            record["level"].as_str(),
            record["message"].as_str(),
        ) else {
            skipped = true;
            continue;
        };
        if !time_pattern.is_match(time)
            || DateTime::parse_from_rfc3339(time)
                .ok()
                .map(|d| d.to_rfc3339_opts(SecondsFormat::Millis, true))
                .as_deref()
                != Some(time)
            || !["stdout", "stderr"].contains(&level)
        {
            skipped = true;
            continue;
        }
        count += 1;
        let clean = replace(message, "\u{1b}\\[[0-?]*[ -/]*[@-~]", "");
        let clean: String = clean.chars().filter(|c| !c.is_control()).collect();
        let state = &mut private_blocks[usize::from(level == "stderr")];
        let mut withhold = *state;
        for marker in regex(r"-----(?:BEGIN|END) [A-Z ]*PRIVATE KEY-----").find_iter(&clean) {
            withhold = true;
            *state = marker.as_str().starts_with("-----BEGIN");
        }
        let (text, truncated) = if withhold {
            ("[REDACTED]".to_owned(), false)
        } else {
            redact_line(message, s.service_root, s.workspace_root)
        };
        if stream != "combined" && level != stream {
            continue;
        }
        if !text.to_lowercase().contains(&search.to_lowercase()) {
            continue;
        }
        rows.push(Row {
            row_id: format!(
                "log-row-{}",
                &digest(format!("{run_identity}:{}:{index}:{line}", capture.offset))[..40]
            ),
            service_id: s.service_id.into(),
            stream: level.into(),
            run_id: run_identity.clone(),
            time: time.into(),
            text,
            truncated,
        });
    }
    if count == 0 && skipped {
        return Err(unavailable());
    }
    let before = end.unwrap_or(rows.len());
    if before > rows.len() {
        return Err(invalid());
    }
    let mut start = before;
    let mut wire = 0;
    while start > before.saturating_sub(limit) {
        let size = serde_json::to_vec(&rows[start - 1]).unwrap().len() + 1;
        if wire + size > 240000 {
            break;
        }
        wire += size;
        start -= 1;
    }
    let next_cursor = if start > 0 {
        Some(
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&json!([revision, start, expires])).unwrap()),
        )
    } else {
        None
    };
    Ok(Page {
        snapshot_id: revision.clone(),
        source_revision: revision,
        rows: rows.drain(start..before).collect(),
        next_cursor,
        expires_at: iso(expires)?,
        truncated: partial || skipped,
    })
}
#[derive(Debug, Serialize)]
pub struct RingProjection {
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub captured_times_available: bool,
}
/// Redacts bounded raw output without inventing event times or stream interleaving.
pub fn project_rings(
    s: &Selection<'_>,
    stdout: &[u8],
    stdout_dropped: u64,
    stderr: &[u8],
    stderr_dropped: u64,
) -> Result<RingProjection, LogError> {
    if stdout.len() > MAX_WINDOW_BYTES || stderr.len() > MAX_WINDOW_BYTES {
        return Err(invalid());
    }
    // A dropped prefix could split a secret marker, so withhold that stream entirely.
    let (out, ot) = if stdout_dropped > 0
        || (!stdout.is_empty() && !stdout.ends_with(b"\n"))
        || std::str::from_utf8(stdout).is_err()
    {
        (String::new(), true)
    } else {
        redact_line(
            &String::from_utf8_lossy(stdout),
            s.service_root,
            s.workspace_root,
        )
    };
    let (err, et) = if stderr_dropped > 0
        || (!stderr.is_empty() && !stderr.ends_with(b"\n"))
        || std::str::from_utf8(stderr).is_err()
    {
        (String::new(), true)
    } else {
        redact_line(
            &String::from_utf8_lossy(stderr),
            s.service_root,
            s.workspace_root,
        )
    };
    Ok(RingProjection {
        stdout: out,
        stderr: err,
        stdout_truncated: ot,
        stderr_truncated: et,
        captured_times_available: false,
    })
}
pub fn rings_page(
    _s: &Selection<'_>,
    _stdout: &[u8],
    _stdout_dropped: u64,
    _stderr: &[u8],
    _stderr_dropped: u64,
) -> Result<Page, LogError> {
    Err(unavailable())
}
