//! Bounded pure fragment fixture. No file reads, release trust or command route.
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Read;
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
enum Request {
    Metadata {
        version: Option<String>,
        tag: Option<String>,
        release: Option<String>,
    },
    Direct {
        value: Option<String>,
        sha256: Option<String>,
    },
    Entry {
        content: String,
        asset: String,
    },
}
fn main() -> Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 4 * 1024 * 1024, "release input limit");
    let request = serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
    use lasso_native::release_projection as p;
    let result: Value = match request {
        Request::Metadata {
            version,
            tag,
            release,
        } => json!(p::metadata_findings(
            version.as_deref(),
            tag.as_deref(),
            release.as_deref()
        )?),
        Request::Direct { value, sha256 } => {
            json!(p::direct_checksum(value.as_deref(), sha256.as_deref())?)
        }
        Request::Entry { content, asset } => json!(p::checksum_entry(&content, &asset)?),
    };
    println!("{result}");
    Ok(())
}
