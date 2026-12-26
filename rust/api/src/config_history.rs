//! Compare bounded private editor documents only after structural redaction.
use regex::Regex;
use serde_json::{Value as V, json};
use std::sync::LazyLock;

static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    "(?i)auth|bearer|cookie|credential|env|key|password|private|secret|token|executable|args|command|stdin|payload|template|content|^script$"
).unwrap()
});
static VALUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"Bearer\s+[A-Za-z0-9._~+/-]{12,}|https?://[^\s/:]+:[^\s/@]{6,}@|AKIA[0-9A-Z]{16}|gh[pousr]_[A-Za-z0-9_]{20,}|SERVICE_LASSO_FAKE_SECRET_SENTINEL_[A-Z_]+_DO_NOT_USE"
).unwrap()
});
fn scrub(v: &mut V) {
    match v {
        V::Object(map) => {
            if map.keys().any(|k| {
                k.contains(['/', '\\']) || VALUE.is_match(k) || k.chars().any(char::is_control)
            }) {
                *v = json!("[redacted]");
                return;
            }
            for (key, value) in map {
                if PRIVATE.is_match(key) {
                    *value = json!("[redacted]");
                } else {
                    scrub(value)
                }
            }
        }
        V::Array(list) => list.iter_mut().for_each(scrub),
        V::String(s) => {
            *s = if s.contains(['/', '\\'])
                || s.contains("-----BEGIN")
                || s.chars().any(char::is_control)
            {
                "[redacted]".into()
            } else {
                VALUE.replace_all(s, "[REDACTED]").into_owned()
            };
        }
        _ => (),
    }
}
const INPUT: usize = 2000;
const OUTPUT: usize = 400;
const WIDTH: usize = 4096;
fn redacted(content: &str) -> anyhow::Result<Vec<String>> {
    anyhow::ensure!(content.len() <= 32768, "editor limit");
    let mut data = lasso_state::decode_bounded_json(content.as_bytes())?;
    anyhow::ensure!(data.is_object(), "editor document");
    scrub(&mut data);
    Ok(serde_json::to_string_pretty(&data)?
        .lines()
        .map(str::to_owned)
        .collect())
}
pub fn compare(before: &str, after: &str) -> anyhow::Result<V> {
    let mut a = redacted(before)?;
    let mut b = redacted(after)?;
    let mut truncated = a.len() > INPUT || b.len() > INPUT;
    a.truncate(INPUT);
    b.truncate(INPUT);
    // At most 2001*2001 u16 entries. Equal-cost edits remove first, like v2.
    let stride = b.len() + 1;
    let mut table = vec![0u16; (a.len() + 1) * stride];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let k = i * stride + j;
            table[k] = if a[i] == b[j] {
                table[k + stride + 1] + 1
            } else {
                table[k + stride].max(table[k + 1])
            };
        }
    }
    let (mut i, mut j, mut added, mut removed) = (0, 0, 0, 0);
    let mut lines = Vec::new();
    while i < a.len() || j < b.len() {
        let k = i * stride + j;
        let (kind, text) = if i < a.len() && j < b.len() && a[i] == b[j] {
            i += 1;
            j += 1;
            ("context", &a[i - 1])
        } else if j == b.len() || (i < a.len() && table[k + stride] >= table[k + 1]) {
            removed += 1;
            i += 1;
            ("removed", &a[i - 1])
        } else {
            added += 1;
            j += 1;
            ("added", &b[j - 1])
        };
        if lines.len() == OUTPUT {
            truncated = true;
            continue;
        }
        let mut end = 0;
        let mut width = 0;
        for ch in text.chars() {
            width += ch.len_utf16();
            if width > WIDTH {
                truncated = true;
                break;
            }
            end += ch.len_utf8();
        }
        lines.push(json!({"kind":kind,"text":&text[..end]}));
    }
    Ok(json!({"lines":lines,"truncated":truncated,"summary":{"added":added,"removed":removed}}))
}

pub fn route(q: &crate::Query) -> Option<(String, &str)> {
    use crate::Role;
    if q.role != Role::Admin {
        return None;
    }
    let path = q.target.split('?').next()?;
    let (raw, tail) = path
        .strip_prefix("/api/operator/v2/services/")?
        .split_once("/config/")?;
    let id = raw.replace("%40", "@");
    if !q.services.iter().any(|s| s["id"] == id) {
        return None;
    }
    let action = match (q.method.as_str(), tail) {
        ("POST", other)
            if other.starts_with("backups/")
                && !q.target.contains('?')
                && other.ends_with("/restore/preview") =>
        {
            "restore-preview"
        }
        ("POST", other)
            if other.starts_with("backups/")
                && !q.target.contains('?')
                && other.ends_with("/restore/execute") =>
        {
            "restore-execute"
        }
        ("GET", "backups") => "history",
        ("GET", "drift") => "drift",
        ("GET", other) if other.starts_with("backups/") && other.ends_with("/diff") => "diff",
        _ => return None,
    };
    Some((id, action))
}
