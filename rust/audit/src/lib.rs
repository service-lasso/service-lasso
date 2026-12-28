//! Pure reference-store audit encoding. The caller owns locking and durable byte custody.
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fmt;

pub const MAX_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_EVENTS: usize = 4096;
pub const MAX_LINE_BYTES: usize = 65536;

/// Errors contain classifications only, never supplied data, paths or secrets.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AuditError {
    #[error("audit input exceeds supported bounds")]
    Bounds,
    #[error("invalid audit JSONL")]
    Json,
    #[error("unsupported audit schema or canonicalization")]
    Unsupported,
    #[error("invalid audit chain")]
    Chain,
    #[error("contradictory audit event identifier")]
    Conflict,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppendPlan {
    pub event: Value,
    /// None denotes a validated exact replay. Caller must append atomically under its lock.
    pub line: Option<String>,
}

// serde_json::Value otherwise silently accepts duplicate keys. Reject ambiguity at every level.
struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Unique;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("unique JSON")
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Unique, E> {
                serde_json::Number::from_f64(v)
                    .map(|n| Unique(Value::Number(n)))
                    .ok_or_else(|| E::custom("number"))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_string<E: de::Error>(self, v: String) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Unique, E> {
                Ok(Unique(Value::Null))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Unique, A::Error> {
                let mut v = Vec::new();
                while let Some(Unique(x)) = a.next_element()? {
                    v.push(x);
                }
                Ok(Unique(Value::Array(v)))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Unique, A::Error> {
                let mut v = Map::new();
                while let Some(k) = a.next_key::<String>()? {
                    if v.contains_key(&k) {
                        return Err(de::Error::custom("duplicate"));
                    }
                    let Unique(x) = a.next_value()?;
                    v.insert(k, x);
                }
                Ok(Unique(Value::Object(v)))
            }
        }
        d.deserialize_any(V)
    }
}

fn parse(line: &str) -> Result<Value, AuditError> {
    if line.len() > MAX_LINE_BYTES {
        return Err(AuditError::Bounds);
    }
    serde_json::from_str::<Unique>(line)
        .map(|v| v.0)
        .map_err(|_| AuditError::Json)
}
fn safe_integer(value: &Value) -> bool {
    value
        .as_i64()
        .is_some_and(|n| n.unsigned_abs() <= 9_007_199_254_740_991)
}
fn metadata(v: &Value, depth: usize) -> Result<(), AuditError> {
    if depth > 8 {
        return Err(AuditError::Bounds);
    }
    match v {
        Value::Number(_) if !safe_integer(v) => return Err(AuditError::Unsupported),
        Value::Array(a) => {
            if a.len() > 256 {
                return Err(AuditError::Bounds);
            }
            for x in a {
                metadata(x, depth + 1)?;
            }
        }
        Value::Object(m) => {
            if m.len() > 64 {
                return Err(AuditError::Bounds);
            }
            for (key, x) in m {
                // This subset has the same order under JS localeCompare and byte ordering.
                if key.len() > 64
                    || !key.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                    || !key
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                    || matches!(
                        key.as_str(),
                        "password"
                            | "token"
                            | "secret"
                            | "authorization"
                            | "cookie"
                            | "privatekey"
                            | "body"
                            | "raw"
                    )
                {
                    return Err(AuditError::Unsupported);
                }
                metadata(x, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}
const REQUIRED: &[&str] = &[
    "id",
    "timestamp",
    "source",
    "action",
    "actor",
    "outcome",
    "statusCode",
    "summary",
    "reason",
    "correlationId",
    "relatedRevisionId",
    "chainId",
];
const OPTIONAL: &[&str] = &[
    "subject",
    "serviceId",
    "method",
    "routeTemplate",
    "metadata",
];
const CHAIN: &[&str] = &["sequence", "previousHash", "eventHash", "chainStatus"];
// Each complete set sorts identically by bytes and by the prior localeCompare.
fn previous_metadata(v: &Value) -> bool {
    let Some(map) = v.as_object() else {
        return false;
    };
    let mut keys: Vec<_> = map.keys().map(String::as_str).collect();
    keys.sort_unstable();
    matches!(
        keys.as_slice(),
        ["runId", "runStatus"]
            | ["clientAddress", "forceSso", "method"]
            | ["action", "clientId", "targetCount", "targetIds"]
            | [
                "action",
                "cancellationSupported",
                "clientId",
                "operationId",
                "targetCount",
                "targetIds"
            ]
    ) && map.iter().all(|(key, x)| match key.as_str() {
        "forceSso" | "cancellationSupported" => x.is_boolean(),
        "targetCount" => {
            x.as_u64().is_some_and(|n| n <= 256)
                && v["targetIds"]
                    .as_array()
                    .is_some_and(|a| Some(a.len() as u64) == x.as_u64())
        }
        "targetIds" => x
            .as_array()
            .is_some_and(|a| a.len() <= 256 && a.iter().all(Value::is_string)),
        _ => x.is_string(),
    })
}
fn validate(v: &Value, chained: bool, previous: bool) -> Result<(), AuditError> {
    let m = v.as_object().ok_or(AuditError::Unsupported)?;
    if m.keys().any(|k| {
        !REQUIRED.contains(&k.as_str())
            && !OPTIONAL.contains(&k.as_str())
            && !(chained && CHAIN.contains(&k.as_str()))
    }) {
        return Err(AuditError::Unsupported);
    }
    if chained && CHAIN.iter().any(|key| !m.contains_key(*key)) {
        return Err(AuditError::Chain);
    }
    for &key in REQUIRED {
        let x = m.get(key).ok_or(AuditError::Unsupported)?;
        match key {
            "statusCode" => {
                if !x.as_u64().is_some_and(|n| (100..=599).contains(&n)) {
                    return Err(AuditError::Unsupported);
                }
            }
            "reason" | "relatedRevisionId" => {
                if !x.is_null() && !x.is_string() {
                    return Err(AuditError::Unsupported);
                }
            }
            _ => {
                if !x.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 4096) {
                    return Err(AuditError::Unsupported);
                }
            }
        }
    }
    let id = v["id"].as_str().unwrap();
    if id.len() > 200
        || !id.as_bytes()[0].is_ascii_alphanumeric()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
    {
        return Err(AuditError::Unsupported);
    }
    if !matches!(v["outcome"].as_str(), Some("success" | "failure")) {
        return Err(AuditError::Unsupported);
    }
    let timestamp = v["timestamp"].as_str().unwrap();
    if timestamp.len() != 24
        || !timestamp.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b'T',
            13 | 16 => b == b':',
            19 => b == b'.',
            23 => b == b'Z',
            _ => b.is_ascii_digit(),
        })
    {
        return Err(AuditError::Unsupported);
    }
    let part = |range: std::ops::Range<usize>| timestamp[range].parse::<u32>().unwrap();
    let year = part(0..4);
    let month = part(5..7);
    let day = part(8..10);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    };
    if day == 0 || day > days || part(11..13) > 23 || part(14..16) > 59 || part(17..19) > 59 {
        return Err(AuditError::Unsupported);
    }
    for &key in &OPTIONAL[..4] {
        if m.get(key).is_some_and(|x| !x.is_string()) {
            return Err(AuditError::Unsupported);
        }
    }
    if let Some(x) = m.get("metadata") {
        if !x.is_object() {
            return Err(AuditError::Unsupported);
        }
        if !(previous && previous_metadata(x)) {
            metadata(x, 0)?;
        }
    }
    if serde_json::to_vec(v)
        .map_err(|_| AuditError::Unsupported)?
        .len()
        > MAX_LINE_BYTES - 1
    {
        return Err(AuditError::Bounds);
    }
    Ok(())
}
fn payload(v: &Value) -> Value {
    let mut m = v.as_object().unwrap().clone();
    for &k in CHAIN {
        m.remove(k);
    }
    Value::Object(m)
}
fn canonical(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            out.push('{');
            let mut keys: Vec<_> = m.keys().collect();
            keys.sort_unstable();
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap());
                out.push(':');
                canonical(&m[key], out);
            }
            out.push('}');
        }
        Value::Array(a) => {
            out.push('[');
            for (index, value) in a.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                canonical(value, out);
            }
            out.push(']');
        }
        _ => out.push_str(&serde_json::to_string(v).unwrap()),
    }
}
fn hash(v: &Value) -> String {
    let mut m = v.as_object().unwrap().clone();
    m.remove("eventHash");
    m.remove("chainStatus");
    let mut bytes = String::new();
    canonical(&Value::Object(m), &mut bytes);
    format!("{:x}", Sha256::digest(bytes.as_bytes()))
}

/// Verify supervisor-supplied files concatenated in reference-store file order.
/// Empty input is a valid empty chain. Unsupported encodings fail rather than guessing.
pub fn verify_jsonl(existing: &str) -> Result<Vec<Value>, AuditError> {
    verify_chain(existing, false)
}
/// Read-only protected rehearsal. Mixed-case reference events remain ineligible for append.
pub fn verify_protected_reference(existing: &str) -> Result<Vec<Value>, AuditError> {
    verify_chain(existing, true)
}
fn verify_chain(existing: &str, prior: bool) -> Result<Vec<Value>, AuditError> {
    if existing.len() > MAX_BYTES {
        return Err(AuditError::Bounds);
    }
    let mut events = Vec::new();
    let mut ids = HashSet::new();
    let mut previous = Value::Null;
    let mut chain = None;
    for raw_line in existing.split('\n') {
        if raw_line.len() > MAX_LINE_BYTES {
            return Err(AuditError::Bounds);
        }
        // Deliberately narrow to JSON whitespace. Rust trim also removes NEL,
        // which ECMAScript trim/JSON.parse do not accept as record padding.
        let line = raw_line.trim_matches([' ', '\t', '\r']);
        if line.is_empty() {
            continue;
        }
        if events.len() >= MAX_EVENTS {
            return Err(AuditError::Bounds);
        }
        let v = parse(line)?;
        validate(&v, true, prior)?;
        if !ids.insert(v["id"].as_str().unwrap().to_owned()) {
            return Err(AuditError::Conflict);
        }
        if chain.as_ref().is_some_and(|c| c != &v["chainId"])
            || v["sequence"].as_u64() != Some(events.len() as u64 + 1)
            || v["previousHash"] != previous
            || v["chainStatus"] != "verified"
            || v["eventHash"].as_str() != Some(hash(&v).as_str())
        {
            return Err(AuditError::Chain);
        }
        chain = Some(v["chainId"].clone());
        previous = v["eventHash"].clone();
        events.push(v);
    }
    Ok(events)
}

/// Required payload fields are the reference store fields before chain assignment.
/// IDs, timestamps and correlation IDs are caller-generated; no clocks or randomness are used.
pub fn plan_append(existing: &str, event: Value) -> Result<AppendPlan, AuditError> {
    validate(&event, false, false)?;
    let events = verify_jsonl(existing)?;
    if let Some(old) = events.iter().find(|x| x["id"] == event["id"]) {
        return if payload(old) == event {
            Ok(AppendPlan {
                event: old.clone(),
                line: None,
            })
        } else {
            Err(AuditError::Conflict)
        };
    }
    if events.len() >= MAX_EVENTS {
        return Err(AuditError::Bounds);
    }
    if events
        .last()
        .is_some_and(|x| x["chainId"] != event["chainId"])
    {
        return Err(AuditError::Chain);
    }
    let mut v = event;
    v["sequence"] = (events.len() as u64 + 1).into();
    v["previousHash"] = events
        .last()
        .map(|x| x["eventHash"].clone())
        .unwrap_or(Value::Null);
    v["chainStatus"] = "verified".into();
    v["eventHash"] = hash(&v).into();
    let line = format!("{}\n", serde_json::to_string(&v).unwrap());
    if line.len() > MAX_LINE_BYTES || existing.len() + line.len() > MAX_BYTES {
        return Err(AuditError::Bounds);
    }
    // An unterminated final line must not be concatenated directly with a new event.
    let line = if !existing.is_empty() && !existing.ends_with('\n') {
        format!("\n{line}")
    } else {
        line
    };
    if existing.len() + line.len() > MAX_BYTES {
        return Err(AuditError::Bounds);
    }
    Ok(AppendPlan {
        event: v,
        line: Some(line),
    })
}
