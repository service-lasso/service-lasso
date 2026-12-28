//! Both the supervisor and isolated worker classify the same narrow route.
use super::{Query, Role};
pub fn route(q: &Query) -> Option<Option<String>> {
    let path = q.target.split('?').next()?;
    if q.method == "GET"
        && path == "/api/services/meta"
        && matches!(q.role, Role::Admin | Role::Observer)
    {
        return Some(None);
    }
    if q.method != "PATCH" || q.role != Role::Admin {
        return None;
    }
    let id = path.strip_prefix("/api/services/")?.strip_suffix("/meta")?;
    decode_segment(id).map(Some)
}

fn decode_segment(id: &str) -> Option<String> {
    let mut input = id.bytes();
    let mut decoded = Vec::new();
    while let Some(b) = input.next() {
        decoded.push(if b == b'%' {
            let high = char::from(input.next()?).to_digit(16)?;
            let low = char::from(input.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            b
        });
    }
    let value = String::from_utf8(decoded).ok()?;
    (!matches!(value.as_str(), "" | "." | "..")
        && !value.contains(['/', '\\'])
        && !value.chars().any(char::is_control))
    .then_some(value)
}

#[test]
fn decode_only_one_segment() {
    for value in [
        "", "%", "%2", "%ab", "%GG", "%2f", "%5C", "%00", "%2e%2e", "a/b",
    ] {
        assert_eq!(decode_segment(value), None);
    }
    assert_eq!(decode_segment("%40a%2Db%252D").as_deref(), Some("@a-b%2D"));
}

pub fn operator_target(target: &str) -> Option<String> {
    decode_segment(
        target
            .split('?')
            .next()?
            .strip_prefix("/api/operator/v2/services/")?
            .strip_suffix("/meta")?,
    )
}
pub fn allowed(q: &Query) -> bool {
    match q.method.as_str() {
        "GET" => matches!(q.role, Role::Admin | Role::Observer),
        "PATCH" => q.role == Role::Admin,
        _ => false,
    }
}
pub fn advertise(q: &Query, data: &mut serde_json::Value) {
    use serde_json::json;
    let mut read = data["capabilities"][0].clone();
    read["id"] = json!("service_meta_read");
    let Some(caps) = data["capabilities"].as_array_mut() else {
        return;
    };
    caps.push(read.clone());
    if q.target.split_once('?').is_some_and(|(_, s)| {
        url::form_urlencoded::parse(s.as_bytes())
            .find(|(k, _)| k == "metadata")
            .is_some_and(|(_, v)| v == "cas")
    }) {
        read["id"] = json!("service_meta_patch");
        read["requiredProfile"] = json!("operator");
        read["requiredScopes"] = json!(["service-lasso:read", "service-lasso:config:write"]);
        read["bindingRequirements"] = json!(["metadata_revision"]);
        if q.role != Role::Admin {
            read["availability"] =
                json!({"supported":true,"available":false,"reasonCode":"permission_denied"});
        }
        caps.push(read);
    }
}
