//! Classification only: raw editor documents never enter the isolated policy worker.
use crate::{Query, Role};
pub fn route(method: &str, target: &str) -> Option<String> {
    if !matches!(method, "GET" | "PUT") {
        return None;
    }
    let path = target.split('?').next()?;
    let raw = path
        .strip_prefix("/api/services/")?
        .strip_suffix("/config")?;
    let mut input = raw.bytes();
    let mut output = Vec::new();
    while let Some(b) = input.next() {
        output.push(if b == b'%' {
            let a = char::from(input.next()?).to_digit(16)?;
            let b = char::from(input.next()?).to_digit(16)?;
            (a * 16 + b) as u8
        } else {
            b
        });
    }
    let id = String::from_utf8(output).ok()?;
    (!id.is_empty() && !id.contains(['/', '\\']) && !id.chars().any(char::is_control)).then_some(id)
}
pub fn allowed(q: &Query) -> bool {
    q.role == Role::Admin && route(&q.method, &q.target).is_some()
}
