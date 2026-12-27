//! Pure release-report fragments over caller-supplied observations, never asset authority.
use anyhow::{Result, ensure};
use serde_json::{Value, json};
const MAX: usize = 4 * 1024 * 1024;
fn whitespace(c: char) -> bool {
    c == '\u{feff}' || c.is_whitespace() && c != '\u{85}'
}
fn optional(value: Option<&str>) -> Option<&str> {
    value
        .map(|s| s.trim_matches(whitespace))
        .filter(|s| !s.is_empty())
}
pub fn normalized_sha256(value: Option<&str>) -> Option<String> {
    let value = optional(value)?;
    (value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}
/// First matching row, matching the canonical host's path.basename semantics.
pub fn checksum_entry(content: &str, asset: &str) -> Result<Option<String>> {
    ensure!(
        content.len() <= MAX && asset.len() <= 4096,
        "release observation limit"
    );
    for line in content.split('\n') {
        let line = line.trim_matches(whitespace);
        if line.starts_with('#') || line.len() < 66 || !line.is_char_boundary(64) {
            continue;
        }
        let (prefix, rest) = line.split_at(64);
        let Some(digest) = normalized_sha256(Some(prefix)) else {
            continue;
        };
        if !rest.chars().next().is_some_and(whitespace) {
            continue;
        }
        let name = rest
            .trim_start_matches(whitespace)
            .strip_prefix('*')
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| rest.trim_start_matches(whitespace));
        if name.is_empty()
            || name
                .chars()
                .any(|c| matches!(c, '\r' | '\n' | '\u{2028}' | '\u{2029}'))
        {
            continue;
        }
        let name = name.trim_matches(whitespace);
        if host_basename(name) == asset {
            return Ok(Some(digest));
        }
    }
    Ok(None)
}
// Lexical metadata basename only. Never resolves or opens a path.
pub(crate) fn host_basename(name: &str) -> &str {
    let separator = |c: char| c == '/' || cfg!(windows) && c == '\\';
    let name = name.trim_end_matches(separator);
    let name = if cfg!(windows)
        && name.as_bytes().get(1) == Some(&b':')
        && name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
    {
        &name[2..]
    } else {
        name
    };
    name.rsplit(separator).next().unwrap_or("")
}
/// The source label follows the canonical checksum.value truthiness, even if its
/// malformed value caused the actual checksum bytes to fall back to sha256.
pub fn direct_checksum(
    value: Option<&str>,
    sha256: Option<&str>,
) -> Result<Option<(String, &'static str)>> {
    ensure!(
        value.is_none_or(|s| s.len() <= 4096) && sha256.is_none_or(|s| s.len() <= 4096),
        "release checksum limit"
    );
    Ok(normalized_sha256(value)
        .or_else(|| normalized_sha256(sha256))
        .map(|digest| {
            (
                digest,
                if value.is_some_and(|s| !s.is_empty()) {
                    "manifest-checksum"
                } else {
                    "manifest-sha256"
                },
            )
        }))
}
pub fn metadata_findings(
    version: Option<&str>,
    tag: Option<&str>,
    release: Option<&str>,
) -> Result<Vec<Value>> {
    ensure!(
        [version, tag, release]
            .into_iter()
            .flatten()
            .all(|s| s.len() <= 4096),
        "release metadata limit"
    );
    let release = optional(release);
    let tag = optional(tag);
    let effective = release.or(tag);
    let mut rows = Vec::new();
    let mut add = |code: &str, message: String| {
        rows.push(json!({"severity":"error","code":code,"message":message}))
    };
    if optional(version).is_none() {
        add(
            "missing-runtime-version",
            "service.json must include runtime/service version metadata.".into(),
        );
    }
    match effective {
        None => add(
            "missing-release-version",
            "Release verification requires artifact.source.tag or --release-version.".into(),
        ),
        Some(value) => {
            let valid = regex::Regex::new(r"(?i)^[0-9]{4}\.[0-9]{1,2}\.[0-9]{1,2}-[0-9a-f]{7,40}$")
                .unwrap()
                .is_match(value);
            if !valid {
                add(
                    "invalid-release-version",
                    format!("Release version \"{value}\" must use yyyy.m.d-<shortsha>."),
                );
            }
        }
    }
    if let (Some(release), Some(tag)) = (release, tag)
        && release != tag
    {
        add(
            "release-version-mismatch",
            format!(
                "--release-version \"{release}\" does not match artifact.source.tag \"{tag}\"."
            ),
        );
    }
    Ok(rows)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checksum_order_and_ecmascript_whitespace_are_preserved() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        assert_eq!(
            checksum_entry(
                &format!("# comment\n{a}\u{feff}*sub/payload\n{b} payload"),
                "payload"
            )
            .unwrap(),
            Some(a)
        );
        assert_eq!(
            checksum_entry(&format!("{b}\u{85}payload"), "payload").unwrap(),
            None
        );
        assert_eq!(
            checksum_entry(&format!("{b} *"), "*").unwrap(),
            Some(b.to_ascii_lowercase())
        );
        assert_eq!(
            direct_checksum(Some("bad"), Some(&b)).unwrap(),
            Some((b.to_ascii_lowercase(), "manifest-checksum"))
        );
    }
    #[test]
    fn release_pattern_is_lexical_and_limits_precede_projection() {
        assert!(
            metadata_findings(Some("v1"), Some("2026.99.99-ABCDEF0"), None)
                .unwrap()
                .is_empty()
        );
        assert_eq!(metadata_findings(None, None, None).unwrap().len(), 2);
        assert!(checksum_entry(&"x".repeat(MAX + 1), "a").is_err());
        assert!(metadata_findings(Some(&"x".repeat(4097)), None, None).is_err());
    }
}
