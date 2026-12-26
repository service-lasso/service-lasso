//! Port and URL declarations only, with no network admission or effects.
use super::{LIMIT, artifact, trim};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Map, Value};
#[derive(Serialize)]
pub struct NetworkMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    ports: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    portmapping: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    urls: Option<Vec<Url>>,
}
#[derive(Serialize)]
struct Url {
    label: String,
    url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
}
fn mapping(v: Option<&Value>, port: bool) -> Result<Option<Map<String, Value>>> {
    v.map(|v| {
        let map = v.as_object().context("port map required")?;
        let mut out = Map::new();
        for (key, value) in artifact::entries(map) {
            let value = if port {
                let n = value.as_f64().context("integer port required")?;
                ensure!(
                    n.is_finite() && n.fract() == 0.0 && (0.0..=65535.0).contains(&n),
                    "port range"
                );
                Value::from(n as u32)
            } else if let Some(text) = value.as_str() {
                Value::String(text.to_owned())
            } else {
                let n = value
                    .as_f64()
                    .context("string or number port mapping required")?;
                ensure!(n.is_finite(), "finite mapping required");
                Value::String(ryu_js::Buffer::new().format(n).to_owned())
            };
            out.insert(trim(key).to_owned(), value);
        }
        Ok(artifact::ordered(out))
    })
    .transpose()
}
/// Partial declaration normalization; URLs and port selectors remain opaque.
pub fn network(v: &Value) -> Result<NetworkMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(serde_json::to_vec(v)?.len() <= LIMIT, "network input limit");
    let out = NetworkMetadata {
        ports: mapping(v.get("ports"), true)?,
        portmapping: mapping(v.get("portmapping"), false)?,
        urls: v
            .get("urls")
            .map(|v| {
                v.as_array()
                    .context("URL array required")?
                    .iter()
                    .map(|v| {
                        ensure!(v.is_object(), "URL object required");
                        Ok(Url {
                            label: trim(
                                v.get("label")
                                    .and_then(Value::as_str)
                                    .context("URL label required")?,
                            )
                            .to_owned(),
                            url: trim(
                                v.get("url")
                                    .and_then(Value::as_str)
                                    .context("URL text required")?,
                            )
                            .to_owned(),
                            kind: v
                                .get("kind")
                                .and_then(Value::as_str)
                                .map(|s| trim(s).to_owned()),
                        })
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .transpose()?,
    };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "network output limit"
    );
    Ok(out)
}
