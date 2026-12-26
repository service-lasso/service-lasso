//! Qualification-only finite frames. No Runtime, file or process admission.
#[path = "../src/provider_exports.rs"]
mod provider_exports;
use anyhow::{Result, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, stdin},
};
fn main() -> Result<()> {
    let mut bytes = Vec::new();
    stdin().take(1048577).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 1048576, "fixture input limit");
    let input = lasso_state::decode_bounded_json(&bytes)?;
    let cases = input
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("fixture cases required"))?;
    ensure!(
        !cases.is_empty() && cases.len() <= 128,
        "fixture case limit"
    );
    let mut output = Vec::new();
    let mut seen = BTreeSet::new();
    for case in cases {
        ensure!(
            case.as_object().is_some_and(|v| v.len() == 3),
            "invalid fixture case"
        );
        let id = case["caseId"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("fixture case identity"))?;
        ensure!(
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.:@-".contains(&b))
                && seen.insert(id),
            "invalid fixture identity"
        );
        let frame = case["selectors"]
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("fixture selectors"))?;
        let frame = frame
            .iter()
            .map(|(k, v)| {
                Ok((
                    k.clone(),
                    v.as_str()
                        .ok_or_else(|| anyhow::anyhow!("fixture scalar"))?
                        .to_owned(),
                ))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let values = provider_exports::compile(&case["manifest"], &frame)?.into_values();
        let sha = format!("{:x}", Sha256::digest(serde_json::to_vec(&values)?));
        output.push(json!({"caseId":id,"exports":values.len(),"sha256":sha}));
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
