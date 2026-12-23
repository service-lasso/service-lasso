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
