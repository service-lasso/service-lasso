//! Endpoint metadata only; never bind ports, resolve targets or export values.
use super::{LIMIT, required, trim};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::HashSet;
#[derive(Serialize)]
pub struct EndpointMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoints: Option<Vec<Map<String, Value>>>,
}
fn enumeration(v: Option<&Value>, allowed: &[&str]) -> Result<Option<Value>> {
    v.map(|v| {
        ensure!(
            v.as_str().is_some_and(|v| allowed.contains(&v)),
            "invalid endpoint enum"
        );
        Ok(v.clone())
    })
    .transpose()
}
fn number(v: Option<&Value>, min: u32) -> Result<Option<Value>> {
    v.map(|v| {
        let n = v.as_f64().context("port number required")?;
        ensure!(
            n.fract() == 0.0 && n >= f64::from(min) && n <= 65535.0,
            "port bound"
        );
        Ok(Value::from(n as u32))
    })
    .transpose()
}
fn put(out: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        out.insert(key.into(), value);
    }
}
fn port(v: Option<&Value>) -> Result<Option<Value>> {
    v.map(|v| {
        ensure!(v.is_object(), "port object required");
        let mut out = Map::new();
        put(&mut out, "default", number(v.get("default"), 0)?);
        for key in ["strategy", "policy"] {
            put(
                &mut out,
                key,
                enumeration(v.get(key), &["automatic", "preferred", "fixed"])?,
            );
        }
        if let Some(range) = v.get("range") {
            ensure!(range.is_object(), "range object required");
            let start = number(range.get("start"), 1)?.context("range start required")?;
            let end = number(range.get("end"), 1)?.context("range end required")?;
            ensure!(end.as_u64() >= start.as_u64(), "range order");
            let mut range = Map::new();
            range.insert("start".into(), start);
            range.insert("end".into(), end);
            out.insert("range".into(), Value::Object(range));
        }
        Ok(Value::Object(out))
    })
    .transpose()
}
fn text(v: Option<&Value>) -> Result<Option<Value>> {
    v.map(|v| required(v).map(|v| Value::String(v.into())))
        .transpose()
}
/// Partial endpoint declarations, without network or cross-domain admission.
pub fn endpoints(v: &Value) -> Result<EndpointMetadata> {
    ensure!(v.is_object(), "metadata object required");
    ensure!(
        serde_json::to_vec(v)?.len() <= LIMIT,
        "endpoint input limit"
    );
    let endpoints = v
        .get("endpoints")
        .map(|v| -> Result<Vec<Map<String, Value>>> {
            let mut ids = HashSet::new();
            v.as_array()
                .context("endpoint array required")?
                .iter()
                .map(|v| {
                    let source = v.as_object().context("endpoint object required")?;
                    ensure!(
                        !["env", "globalenv", "export", "exports"]
                            .iter()
                            .any(|k| source.contains_key(*k)),
                        "removed endpoint export"
                    );
                    let id = required(v.get("id").context("endpoint id required")?)?;
                    ensure!(
                        id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                            && id
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"_:-".contains(&b)),
                        "invalid endpoint id"
                    );
                    ensure!(ids.insert(id.to_owned()), "duplicate endpoint id");
                    let kind = enumeration(v.get("kind"), &["network", "url", "mount", "device"])?
                        .context("endpoint kind required")?;
                    let url = text(v.get("url"))?;
                    let target = text(v.get("target"))?;
                    ensure!(
                        kind != "network" || v.get("port").is_some(),
                        "network port required"
                    );
                    ensure!(
                        kind != "url" || url.is_some() || target.is_some(),
                        "url target required"
                    );
                    let mut out = Map::new();
                    out.insert("id".into(), Value::String(id.into()));
                    out.insert("kind".into(), kind);
                    put(
                        &mut out,
                        "label",
                        v.get("label")
                            .and_then(Value::as_str)
                            .map(|v| Value::String(trim(v).into())),
                    );
                    for (key, allowed) in [
                        ("direction", &["inbound", "outbound"][..]),
                        ("transport", &["tcp", "udp"][..]),
                        ("protocol", &["http", "https", "tcp", "udp"][..]),
                    ] {
                        put(&mut out, key, enumeration(v.get(key), allowed)?);
                    }
                    put(
                        &mut out,
                        "bind",
                        v.get("bind")
                            .and_then(Value::as_str)
                            .map(|v| Value::String(trim(v).into())),
                    );
                    put(&mut out, "port", port(v.get("port"))?);
                    put(&mut out, "target", target);
                    put(&mut out, "url", url);
                    put(
                        &mut out,
                        "exposure",
                        enumeration(v.get("exposure"), &["local", "lan", "public"])?,
                    );
                    for key in ["required", "primary"] {
                        put(
                            &mut out,
                            key,
                            v.get(key)
                                .map(|v| {
                                    v.as_bool()
                                        .map(Value::Bool)
                                        .context("endpoint boolean required")
                                })
                                .transpose()?,
                        );
                    }
                    Ok(out)
                })
                .collect()
        })
        .transpose()?;
    let out = EndpointMetadata { endpoints };
    ensure!(
        serde_json::to_vec(&out)?.len() <= LIMIT,
        "endpoint output limit"
    );
    Ok(out)
}
