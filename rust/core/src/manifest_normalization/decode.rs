//! Dedicated manifest-only numeric interpretation. Never use for state journals.
use super::LIMIT;
use anyhow::{Context, Result, ensure};
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Number, Value, value::RawValue};
use std::fmt;
struct Object(Vec<(String, Box<RawValue>)>);
impl<'de> Deserialize<'de> for Object {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Object;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("bounded manifest object")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut access: A,
            ) -> std::result::Result<Object, A::Error> {
                let mut out = Vec::new();
                let mut seen = std::collections::HashSet::new();
                while let Some(key) = access.next_key::<String>()? {
                    if out.len() >= 256 || key.chars().count() > 4096 || !seen.insert(key.clone()) {
                        return Err(de::Error::custom("manifest object quota or duplicate"));
                    }
                    out.push((key, access.next_value::<Box<RawValue>>()?));
                }
                Ok(Object(out))
            }
        }
        d.deserialize_map(V)
    }
}
struct Array(Vec<Box<RawValue>>);
impl<'de> Deserialize<'de> for Array {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Array;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("bounded manifest array")
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Array, A::Error> {
                let mut out = Vec::new();
                while let Some(value) = seq.next_element::<Box<RawValue>>()? {
                    if out.len() >= 4096 {
                        return Err(de::Error::custom("manifest array quota"));
                    }
                    out.push(value);
                }
                Ok(Array(out))
            }
        }
        d.deserialize_seq(V)
    }
}
fn convert(raw: &RawValue, depth: usize) -> Result<Value> {
    ensure!(depth <= 32, "manifest depth quota");
    let text = raw.get();
    match text
        .as_bytes()
        .first()
        .copied()
        .context("empty manifest value")?
    {
        b'{' => {
            let Object(entries) = serde_json::from_str(text)?;
            let mut out = Map::new();
            for (key, raw) in entries {
                out.insert(key, convert(&raw, depth + 1)?);
            }
            Ok(Value::Object(out))
        }
        b'[' => {
            let Array(entries) = serde_json::from_str(text)?;
            Ok(Value::Array(
                entries
                    .iter()
                    .map(|v| convert(v, depth + 1))
                    .collect::<Result<_>>()?,
            ))
        }
        b'"' => {
            let value: String = serde_json::from_str(text)?;
            ensure!(
                value.chars().count() <= 1024 * 1024,
                "manifest string quota"
            );
            Ok(Value::String(value))
        }
        b't' | b'f' | b'n' => Ok(serde_json::from_str(text)?),
        _ => {
            // RawValue has already validated JSON numeric grammar. Rust's f64
            // parser rounds the original lexeme, avoiding serde's fast parser.
            let number = text.parse::<f64>()?;
            Ok(Value::Number(
                Number::from_f64(number).context("non-finite manifest number")?,
            ))
        }
    }
}
/// Bounded manifest JSON with JavaScript-style numeric values. This does not
/// validate any manifest domain, authorize discovery or read persisted state.
pub fn decode_manifest(bytes: &[u8]) -> Result<Value> {
    ensure!(bytes.len() <= LIMIT, "manifest byte quota");
    let raw: Box<RawValue> = serde_json::from_slice(bytes)?;
    convert(&raw, 0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_manifest_rounding_is_separate_from_state() {
        let raw = br#"{"terminal":{"enabled":true,"rows":0.9999999999999999}}"#;
        let manifest = decode_manifest(raw).unwrap();
        assert!(super::super::interactive(&manifest).is_err());
        // Enabling raw_value does not change ordinary persisted JSON decoding.
        let old = lasso_state::decode_bounded_json(raw).unwrap();
        assert_eq!(old["terminal"]["rows"].as_f64(), Some(1.0));
        assert!(super::super::interactive(&old).is_ok());
    }
    #[test]
    fn quotas_and_duplicate_keys_still_refuse() {
        for raw in [
            r#"{"a":1,"a":2}"#,
            r#"{"a":{"b":1,"b":2}}"#,
            "1e999",
            "[01]",
            "[+1]",
        ] {
            assert!(decode_manifest(raw.as_bytes()).is_err());
        }
        let deep = format!("{}0{}", "[".repeat(33), "]".repeat(33));
        assert!(decode_manifest(deep.as_bytes()).is_err());
        let wide = format!("[{}]", vec!["0"; 4097].join(","));
        assert!(decode_manifest(wide.as_bytes()).is_err());
    }
}
