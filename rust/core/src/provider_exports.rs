//! Private per-service declarations. This compiler reads no runtime/ambient state
//! and grants no artifact, environment-injection, provider or process authority.
use anyhow::{Result, bail, ensure};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
const MAX_ENTRIES: usize = 256;
const MAX_VALUE: usize = 32768;
const MAX_BYTES: usize = 256 * 1024;

/// Intentionally neither Debug nor Serialize. The eventual owner must validate
/// receipt, selector provenance and consumer scope before using these values.
pub(crate) struct Exports(BTreeMap<String, String>);
impl Exports {
    pub(crate) fn into_values(self) -> BTreeMap<String, String> {
        self.0
    }
}
fn name(key: &str) -> bool {
    let mut chars = key.bytes();
    key.len() <= 128
        && chars
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && chars.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn selector(key: &str) -> bool {
    if name(key) {
        return true;
    }
    let Some(tail) = key.strip_prefix("endpoint.") else {
        return false;
    };
    let Some((id, field)) = tail.split_once('.') else {
        return false;
    };
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        && !field.is_empty()
        && field.bytes().all(|b| b.is_ascii_lowercase())
        && key.len() <= 256
}
fn expand(raw: &str, frame: &BTreeMap<String, String>) -> Result<String> {
    let mut remaining = raw;
    let mut out = String::new();
    while let Some(start) = remaining.find("${") {
        out.push_str(&remaining[..start]);
        let after = &remaining[start + 2..];
        let end = after
            .find('}')
            .ok_or_else(|| anyhow::anyhow!("invalid export selector"))?;
        let key = &after[..end];
        ensure!(selector(key), "unsupported export selector");
        let value = frame
            .get(key)
            .ok_or_else(|| anyhow::anyhow!("unresolved export selector"))?;
        out.push_str(value);
        ensure!(out.len() <= MAX_VALUE, "export value limit");
        remaining = &after[end + 1..];
    }
    out.push_str(remaining);
    ensure!(
        out.len() <= MAX_VALUE && !out.contains('\0') && !out.contains("${"),
        "invalid export value"
    );
    Ok(out)
}

/// `frame` is a finite, already resolved owner-supplied selector observation, not
/// an arbitrary environment or a claim that artifacts/readiness were verified.
/// Registry merging and native consumer wiring are deliberately separate.
pub(crate) fn compile(manifest: &Value, frame: &BTreeMap<String, String>) -> Result<Exports> {
    ensure!(manifest.is_object(), "invalid export source");
    let empty = serde_json::Map::new();
    let declarations = match manifest.get("globalenv") {
        None => &empty,
        Some(value) => value
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("invalid export declarations"))?,
    };
    ensure!(
        declarations.len() <= MAX_ENTRIES && frame.len() <= MAX_ENTRIES,
        "export entry limit"
    );
    if !declarations.is_empty() && manifest.get("broker").is_some() {
        bail!("unsupported Broker export source");
    }
    let mut size = 0usize;
    let mut names = BTreeSet::new();
    for (key, value) in frame {
        ensure!(
            selector(key) && names.insert(key.to_ascii_lowercase()),
            "invalid selector frame"
        );
        ensure!(
            value.len() <= MAX_VALUE && !value.contains('\0') && !value.contains("${"),
            "unresolved selector frame"
        );
        size = size
            .checked_add(key.len() + value.len())
            .ok_or_else(|| anyhow::anyhow!("export frame limit"))?;
        ensure!(size <= MAX_BYTES, "export frame limit");
    }
    let mut result = BTreeMap::new();
    let mut folded = BTreeSet::new();
    let mut input = 0usize;
    let mut output = 0usize;
    for (key, value) in declarations {
        ensure!(
            name(key) && folded.insert(key.to_ascii_lowercase()),
            "invalid export name"
        );
        let value = value
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("invalid export declaration"))?;
        input = input
            .checked_add(key.len() + value.len())
            .ok_or_else(|| anyhow::anyhow!("export declaration limit"))?;
        ensure!(
            value.len() <= MAX_VALUE && input <= MAX_BYTES,
            "export declaration limit"
        );
        let value = expand(value, frame)?;
        output = output
            .checked_add(key.len() + value.len())
            .ok_or_else(|| anyhow::anyhow!("export output limit"))?;
        ensure!(output <= MAX_BYTES, "export output limit");
        result.insert(key.clone(), value);
    }
    Ok(Exports(result))
}
