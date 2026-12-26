use crate::{Error, Result};
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Number, Value};
use std::fmt;

struct Strict(Value);
impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Strict;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("bounded JSON without duplicate keys")
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> std::result::Result<Strict, E> {
                Ok(Strict(Value::Bool(v)))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> std::result::Result<Strict, E> {
                Ok(Strict(v.into()))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> std::result::Result<Strict, E> {
                Ok(Strict(v.into()))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> std::result::Result<Strict, E> {
                Number::from_f64(v)
                    .map(|n| Strict(Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<Strict, E> {
                if v.chars().count() > 1024 * 1024 {
                    return Err(E::custom("string quota"));
                }
                Ok(Strict(v.into()))
            }
            fn visit_unit<E: de::Error>(self) -> std::result::Result<Strict, E> {
                Ok(Strict(Value::Null))
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Strict, A::Error> {
                let mut values = Vec::new();
                while let Some(Strict(value)) = seq.next_element()? {
                    if values.len() >= 4096 {
                        return Err(de::Error::custom("array quota"));
                    }
                    values.push(value);
                }
                Ok(Strict(Value::Array(values)))
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Strict, A::Error> {
                let mut values = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if values.len() >= 256
                        || key.chars().count() > 4096
                        || values.contains_key(&key)
                    {
                        return Err(de::Error::custom("duplicate key or object quota"));
                    }
                    let Strict(value) = map.next_value()?;
                    values.insert(key, value);
                }
                Ok(Strict(Value::Object(values)))
            }
        }
        deserializer.deserialize_any(V)
    }
}

pub(crate) fn parse(bytes: &[u8], max_bytes: usize, max_array: usize) -> Result<Value> {
    if bytes.len() > max_bytes {
        return Err(Error::Oversized);
    }
    let Strict(value) = serde_json::from_slice(bytes).map_err(|_| Error::Corrupt)?;
    bounds(&value, 0, max_array, 8, 4096)?;
    Ok(value)
}

fn bounds(
    value: &Value,
    depth: usize,
    max_array: usize,
    max_depth: usize,
    max_string: usize,
) -> Result<()> {
    if depth > max_depth {
        return Err(Error::Corrupt);
    }
    match value {
        Value::Array(values) => {
            if values.len() > max_array {
                return Err(Error::Corrupt);
            }
            for value in values {
                bounds(value, depth + 1, max_array, max_depth, max_string)?;
            }
        }
        Value::Object(values) => {
            for value in values.values() {
                bounds(value, depth + 1, max_array, max_depth, max_string)?;
            }
        }
        Value::String(value) if value.chars().count() > max_string => return Err(Error::Corrupt),
        _ => (),
    }
    Ok(())
}

pub(crate) fn parse_journal(bytes: &[u8]) -> Result<Value> {
    if bytes.len() > crate::MAX_BYTES {
        return Err(Error::Oversized);
    }
    let Strict(value) = serde_json::from_slice(bytes).map_err(|_| Error::Corrupt)?;
    bounds(&value, 0, 256, 10, 4096)?;
    Ok(value)
}

pub(crate) fn parse_manifest(bytes: &[u8]) -> Result<Value> {
    if bytes.len() > crate::MAX_BYTES {
        return Err(Error::Oversized);
    }
    let Strict(value) = serde_json::from_slice(bytes).map_err(|_| Error::Corrupt)?;
    bounds(&value, 0, 4096, 32, 1024 * 1024)?;
    Ok(value)
}
