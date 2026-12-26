//! Declaration metadata only: paths are never resolved or authorized.
use super::{LIMIT, required};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;
#[derive(Serialize)]
pub struct DeclarationMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    install: Option<Declaration>,
    #[serde(skip_serializing_if = "Option::is_none")]
    config: Option<Declaration>,
}
#[derive(Serialize)]
struct Declaration {
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Vec<File>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    templates: Option<Vec<Template>>,
}
#[derive(Serialize)]
struct File {
    path: String,
    content: String,
}
#[derive(Serialize)]
struct Template {
    source: String,
    target: String,
}
fn entries<T>(
    value: Option<&Value>,
    parse: impl Fn(&Value) -> Result<T>,
) -> Result<Option<Vec<T>>> {
    value
        .map(|v| {
            v.as_array()
                .context("declaration array required")?
                .iter()
                .map(|v| {
                    let entry = v.as_object().context("declaration entry required")?;
                    ensure!(
                        !entry.contains_key("ephemeral"),
                        "removed declaration field"
                    );
                    parse(v)
                })
                .collect()
        })
        .transpose()
}
fn declaration(value: Option<&Value>) -> Result<Option<Declaration>> {
    value
        .map(|v| {
            ensure!(v.is_object(), "declaration object required");
            Ok(Declaration {
                files: entries(v.get("files"), |v| {
                    Ok(File {
                        path: required(v.get("path").context("path required")?)?.into(),
                        content: v
                            .get("content")
                            .and_then(Value::as_str)
                            .context("content required")?
                            .into(),
                    })
                })?,
                templates: entries(v.get("templates"), |v| {
                    Ok(Template {
                        source: required(v.get("source").context("source required")?)?.into(),
                        target: required(v.get("target").context("target required")?)?.into(),
                    })
                })?,
            })
        })
        .transpose()
}
/// Partial declaration parsing; never an effect or whole-manifest admission.
pub fn declarations(value: &Value) -> Result<DeclarationMetadata> {
    ensure!(value.is_object(), "metadata object required");
    ensure!(
        serde_json::to_vec(value)?.len() <= LIMIT,
        "declaration input limit"
    );
    let output = DeclarationMetadata {
        install: declaration(value.get("install"))?,
        config: declaration(value.get("config"))?,
    };
    ensure!(
        serde_json::to_vec(&output)?.len() <= LIMIT,
        "declaration output limit"
    );
    Ok(output)
}
