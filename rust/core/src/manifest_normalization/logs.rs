//! Lexical log metadata only; never open or authorize a filesystem path.
use super::{LIMIT, required};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    log_sources: Option<Vec<Source>>,
}
#[derive(Serialize)]
struct Source {
    id: String,
    label: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pattern: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<String>,
}
fn relative(value: Option<&Value>) -> Result<Option<String>> {
    value
        .map(|v| {
            let text = required(v)?.replace('\\', "/");
            let bytes = text.as_bytes();
            ensure!(
                !text.starts_with('/')
                    && !(bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
                    && !text.split('/').any(|s| s == ".."),
                "relative declaration required"
            );
            Ok(text)
        })
        .transpose()
}
/// Partial lexical declaration validation. Physical file admission stays separate.
pub fn logs(v: &Value) -> Result<LogMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(serde_json::to_vec(v)?.len() <= LIMIT, "log input limit");
    let log_sources = v
        .get("logSources")
        .map(|v| -> Result<Vec<Source>> {
            let mut ids = HashSet::new();
            v.as_array()
                .context("log source array required")?
                .iter()
                .map(|v| {
                    ensure!(v.is_object(), "log source object required");
                    let id = required(v.get("id").context("id required")?)?;
                    ensure!(
                        id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                            && id
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                            && !["default", "stdout", "stderr"].contains(&id),
                        "invalid log id"
                    );
                    ensure!(ids.insert(id.to_owned()), "duplicate log id");
                    let kind = required(v.get("type").context("type required")?)?;
                    ensure!(["file", "glob"].contains(&kind), "invalid log type");
                    let path = relative(v.get("path"))?;
                    let pattern = relative(v.get("pattern"))?;
                    ensure!(
                        if kind == "file" {
                            path.is_some()
                        } else {
                            pattern.is_some()
                        },
                        "required log location"
                    );
                    let format = v
                        .get("format")
                        .map(|v| {
                            let text = v.as_str().context("log format text required")?;
                            ensure!(
                                ["text", "json", "ndjson"].contains(&text),
                                "invalid log format"
                            );
                            Ok(text.to_owned())
                        })
                        .transpose()?;
                    Ok(Source {
                        id: id.into(),
                        label: required(v.get("label").context("label required")?)?.into(),
                        kind: kind.into(),
                        path,
                        pattern,
                        format,
                    })
                })
                .collect()
        })
        .transpose()?;
    let out = LogMetadata { log_sources };
    ensure!(serde_json::to_vec(&out)?.len() <= LIMIT, "log output limit");
    Ok(out)
}
