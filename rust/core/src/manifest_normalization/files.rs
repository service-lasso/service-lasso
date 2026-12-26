//! Lexical root declarations, never filesystem admission.
use super::{LIMIT, required};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
#[derive(Serialize)]
pub struct FilesMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Files>,
}
#[derive(Serialize)]
struct Files {
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    roots: Option<Vec<Root>>,
}
#[derive(Serialize)]
struct Root {
    id: String,
    label: String,
    path: String,
    mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    protected: Option<bool>,
}
fn boolean(v: Option<&Value>) -> Result<Option<bool>> {
    v.map(|v| v.as_bool().context("boolean required"))
        .transpose()
}
pub(super) fn relative(v: &Value) -> Result<String> {
    let text = required(v)?;
    let bytes = text.as_bytes();
    // Match Node's host lexical rule, not std::path's fully-qualified rule.
    let absolute = text.starts_with('/')
        || cfg!(windows)
            && (text.starts_with('\\')
                || bytes.len() >= 3
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && matches!(bytes[2], b'/' | b'\\'));
    ensure!(
        !absolute && !text.split(['/', '\\']).any(|s| s == ".."),
        "relative root declaration required"
    );
    Ok(text.into())
}
/// Partial metadata; returned paths cannot authorize a read or write.
pub fn files(v: &Value) -> Result<FilesMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(serde_json::to_vec(v)?.len() <= LIMIT, "files input limit");
    let files = v
        .get("files")
        .map(|v| -> Result<Files> {
            ensure!(v.is_object(), "files object required");
            let enabled = boolean(v.get("enabled"))?;
            let roots = v
                .get("roots")
                .map(|v| -> Result<Vec<Root>> {
                    let mut ids = HashSet::new();
                    v.as_array()
                        .context("roots array required")?
                        .iter()
                        .map(|v| {
                            ensure!(v.is_object(), "root object required");
                            let id = required(v.get("id").context("root id required")?)?;
                            ensure!(
                                id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                                    && id
                                        .bytes()
                                        .all(|b| b.is_ascii_alphanumeric() || b"_:-".contains(&b)),
                                "invalid root id"
                            );
                            ensure!(ids.insert(id.to_owned()), "duplicate root id");
                            let mode = match v.get("mode") {
                                None => "read-only",
                                Some(v) => v
                                    .as_str()
                                    .filter(|s| ["read-only", "read-write"].contains(s))
                                    .context("invalid root mode")?,
                            };
                            Ok(Root {
                                id: id.into(),
                                label: required(v.get("label").context("label required")?)?.into(),
                                path: relative(v.get("path").context("path required")?)?,
                                mode: mode.into(),
                                hidden: boolean(v.get("hidden"))?,
                                protected: boolean(v.get("protected"))?,
                            })
                        })
                        .collect()
                })
                .transpose()?;
            Ok(Files { enabled, roots })
        })
        .transpose()?;
    let out = FilesMetadata { files };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "files output limit"
    );
    Ok(out)
}
