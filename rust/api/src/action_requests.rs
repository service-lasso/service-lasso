//! Closed action request boundary; authenticated identity is supplied separately.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    Manual,
    Dagu,
    Scheduler,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Body {
    #[serde(default)]
    source: Option<Source>,
    workflow_id: Option<String>,
    schedule_id: Option<String>,
    step_id: Option<String>,
    parent_action_id: Option<String>,
    #[serde(default)]
    actor: Option<Value>,
    #[serde(default)]
    params: Map<String, Value>,
    #[serde(default, deserialize_with = "present")]
    payload: Option<Map<String, Value>>,
    payload_ref: Option<String>,
    #[serde(default, deserialize_with = "present")]
    confirm: Option<bool>,
}
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}
/// Private values deliberately have neither Debug nor Serialize implementations.
pub struct Request {
    pub source: Source,
    pub workflow_id: Option<String>,
    pub schedule_id: Option<String>,
    pub step_id: Option<String>,
    pub parent_action_id: Option<String>,
    pub params: Map<String, Value>,
    pub payload: Option<Map<String, Value>>,
    pub payload_ref: Option<String>,
    pub confirmed: bool,
}
impl Request {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= 65_536, "invalid_body");
        let body: Body = serde_json::from_value(
            lasso_state::decode_bounded_json(bytes).map_err(|_| anyhow::anyhow!("invalid_body"))?,
        )
        .map_err(|_| anyhow::anyhow!("invalid_body"))?;
        // The server replaces the reference's untrusted actor with its own
        // authenticated owner. Parsing it never grants identity or permission.
        drop(body.actor);
        fn text(value: Option<String>) -> Result<Option<String>> {
            value
                .map(|s| {
                    let s = s.trim();
                    ensure!(
                        !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control),
                        "invalid_body"
                    );
                    Ok(s.to_owned())
                })
                .transpose()
        }
        Ok(Self {
            source: body.source.unwrap_or_default(),
            workflow_id: text(body.workflow_id)?,
            schedule_id: text(body.schedule_id)?,
            step_id: text(body.step_id)?,
            parent_action_id: text(body.parent_action_id)?,
            params: body.params,
            payload: body.payload,
            payload_ref: text(body.payload_ref)?,
            confirmed: body.confirm == Some(true),
        })
    }
}
