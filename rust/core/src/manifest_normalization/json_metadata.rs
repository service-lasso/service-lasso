//! JavaScript numeric/key spelling for metadata only, never persisted state.
use super::{artifact, policies};
use serde::{
    Serialize, Serializer,
    ser::{SerializeMap, SerializeSeq},
};
use serde_json::Value;
pub(super) struct JsonMetadata(pub(super) Value);
struct Ref<'a>(&'a Value);
impl Serialize for JsonMetadata {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Ref(&self.0).serialize(serializer)
    }
}
impl Serialize for Ref<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Null => serializer.serialize_unit(),
            Value::Bool(v) => serializer.serialize_bool(*v),
            Value::String(v) => serializer.serialize_str(v),
            Value::Number(_) => policies::finite(Some(self.0))
                .map_err(serde::ser::Error::custom)?
                .ok_or_else(|| serde::ser::Error::custom("metadata number required"))?
                .serialize(serializer),
            Value::Array(v) => {
                let mut seq = serializer.serialize_seq(Some(v.len()))?;
                for v in v {
                    seq.serialize_element(&Ref(v))?;
                }
                seq.end()
            }
            Value::Object(v) => {
                let mut map = serializer.serialize_map(Some(v.len()))?;
                for (k, v) in artifact::entries(v) {
                    map.serialize_entry(k, &Ref(v))?;
                }
                map.end()
            }
        }
    }
}
