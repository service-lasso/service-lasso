//! Closed operator-v2 scalar schema. Never project an arbitrary manifest subtree.
use serde_json::{Value as V, json};
use std::collections::BTreeSet;
const SAFE: i64 = 9_007_199_254_740_991;
#[derive(Clone, Copy)]
enum Field {
    Bool,
    Integer(i64),
    Choice(&'static [&'static str]),
    Text,
}
use Field::*;
const FIELDS: &[(&str, Field)] = &[
    ("enabled", Bool),
    ("autostart", Bool),
    ("serviceorder", Integer(-SAFE)),
    ("monitoring.enabled", Bool),
    ("monitoring.intervalSeconds", Integer(1)),
    ("monitoring.unhealthyThreshold", Integer(1)),
    ("monitoring.startupGraceSeconds", Integer(0)),
    ("restartPolicy.enabled", Bool),
    ("restartPolicy.onCrash", Bool),
    ("restartPolicy.onUnhealthy", Bool),
    ("restartPolicy.maxAttempts", Integer(0)),
    ("restartPolicy.backoffSeconds", Integer(0)),
    ("updates.enabled", Bool),
    (
        "updates.mode",
        Choice(&["disabled", "notify", "download", "install"]),
    ),
    ("updates.track", Text),
    ("updates.checkIntervalSeconds", Integer(60)),
    (
        "updates.runningService",
        Choice(&["skip", "require-stopped", "stop-start", "restart"]),
    ),
    ("files.enabled", Bool),
];
impl Field {
    fn declaration(self) -> (&'static str, V) {
        match self {
            Bool => ("boolean", json!({})),
            Integer(n) => ("integer", json!({"minimum":n,"maximum":SAFE})),
            Choice(values) => ("enum", json!({"values":values})),
            Text => ("string", json!({"maxBytes":4096})),
        }
    }
    fn valid(self, v: &V) -> bool {
        match self {
            Bool => v.is_boolean(),
            Integer(n) => v
                .as_f64()
                .is_some_and(|x| x.fract() == 0. && x >= n as f64 && x <= SAFE as f64),
            Choice(values) => v.as_str().is_some_and(|s| values.contains(&s)),
            Text => v.as_str().is_some_and(|s| {
                s.len() <= 4096
                    && !s
                        .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                        .is_empty()
                    && !s
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
            }),
        }
    }
}
pub fn form(manifest: &V, revision: &str, epoch: &str, editable: bool) -> V {
    let fields:Vec<_>=FIELDS.iter().map(|(selector,field)|{
    let (kind,constraints)=field.declaration();
    let v=selector.split('.').fold(manifest,|v,k|&v[k]);
    let denied=!v.is_null()&&!field.valid(v);
    let value=if denied{&V::Null}else{v};
    let availability=if denied{json!({"supported":true,"available":false,"reasonCode":"permission_denied"})}else{crate::operator::available()};
    json!({"selector":selector,"type":kind,"constraints":constraints,"value":value,"readonly":!editable||denied,"availability":availability})
 }).collect();
    json!({"serviceId":manifest["id"],"definitionRevision":revision,"modelEpoch":epoch,"fields":fields,"catalogs":[],"availability":crate::operator::available()})
}
pub fn draft(manifest: &V, body: &V) -> Result<V, &'static str> {
    const INVALID: &str = "invalid_request";
    const UNSUPPORTED: &str = "unsupported_selector";
    if body.as_object().is_none_or(|o| o.len() != 2)
        || body["expectedRevision"]
            .as_str()
            .is_none_or(|s| s.is_empty() || s.encode_utf16().count() > 200)
    {
        return Err(INVALID);
    }
    let ops = body["operations"]
        .as_array()
        .filter(|a| (1..=128).contains(&a.len()))
        .ok_or(INVALID)?;
    let mut seen = BTreeSet::new();
    let mut next = manifest.clone();
    for op in ops {
        let obj = op.as_object().ok_or(INVALID)?;
        let selector = op["selector"].as_str().ok_or(UNSUPPORTED)?;
        let field = FIELDS
            .iter()
            .find(|(key, _)| *key == selector)
            .ok_or(UNSUPPORTED)?
            .1;
        if !seen.insert(selector) {
            return Err(INVALID);
        }
        let set = match op["op"].as_str() {
            Some("set") if obj.len() == 3 && field.valid(&op["value"]) => true,
            Some("unset") if obj.len() == 2 => false,
            Some("set" | "unset") => return Err(INVALID),
            _ => return Err(UNSUPPORTED),
        };
        let (parent, leaf) = if let Some((k, leaf)) = selector.split_once('.') {
            if next[k].is_null() {
                if !set {
                    continue;
                }
                next[k] = json!({});
            }
            (&mut next[k], leaf)
        } else {
            (&mut next, selector)
        };
        let obj = parent.as_object_mut().ok_or("validation_failed")?;
        if obj
            .get(leaf)
            .is_some_and(|v| !v.is_null() && !field.valid(v))
        {
            return Err("validation_failed");
        }
        if set {
            let value = if matches!(field, Integer(_)) {
                json!(op["value"].as_f64().unwrap() as i64)
            } else {
                op["value"].clone()
            };
            obj.insert(leaf.into(), value);
        } else {
            obj.remove(leaf);
        }
    }
    Ok(next)
}
