//! Bounded capture syntax only, never execution or provider export authority.
use super::{
    LIMIT,
    artifact::{entries, ordered},
    capture_syntax, trim,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
#[derive(Serialize)]
pub struct CaptureMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    outputvarregex: Option<Map<String, Value>>,
}
/// Partial syntax declaration validation, never a Runtime capture permit.
pub fn captures(v: &Value) -> Result<CaptureMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(serde_json::to_vec(v)?.len() <= LIMIT, "capture input limit");
    let outputvarregex = v
        .get("outputvarregex")
        .map(|v| {
            let map = v.as_object().context("capture map required")?;
            ensure!(map.len() <= 32, "capture declaration quota");
            let mut out = Map::new();
            let mut seen = BTreeSet::new();
            let mut bytes = 0usize;
            for (key, value) in entries(map) {
                let key = trim(key);
                ensure!(
                    !key.is_empty() && seen.insert(key.to_owned()),
                    "capture identity required"
                );
                let pattern = value.as_str().context("capture pattern text required")?;
                bytes = bytes
                    .checked_add(pattern.len())
                    .context("capture pattern quota")?;
                ensure!(
                    bytes <= 32768 && capture_syntax::compatible(pattern),
                    "capture syntax outside native envelope"
                );
                regress::Regex::from_unicode(
                    capture_syntax::parser_units(pattern)
                        .context("capture syntax unavailable")?
                        .into_iter(),
                    regress::Flags {
                        no_opt: true,
                        ..Default::default()
                    },
                )
                .map_err(|_| anyhow::anyhow!("capture syntax unavailable"))?;
                out.insert(key.into(), Value::String(pattern.to_owned()));
            }
            Ok::<_, anyhow::Error>(ordered(out))
        })
        .transpose()?;
    let out = CaptureMetadata { outputvarregex };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "capture output limit"
    );
    Ok(out)
}
