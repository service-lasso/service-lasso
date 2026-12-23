//! Decode one dynamic HTTP path segment without changing route boundaries.
pub(super) fn service_id(raw: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(raw.len());
    let mut input = raw.bytes();
    while let Some(byte) = input.next() {
        bytes.push(if byte == b'%' {
            let high = (input.next()? as char).to_digit(16)?;
            let low = (input.next()? as char).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        });
    }
    let id = String::from_utf8(bytes).ok()?;
    (!id.is_empty()
        && !id
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\')))
    .then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_segment_exactly_once() {
        for (raw, expected) in [
            ("%40demo", "@demo"),
            ("d%65mo", "demo"),
            ("%c3%a9", "é"),
            ("%2540", "%40"),
            ("a+b", "a+b"),
        ] {
            assert_eq!(service_id(raw).as_deref(), Some(expected));
        }
        for raw in [
            "", "%", "%4", "%gg", "%ff", "%2f", "%5C", "%00", "%0a", "a/b",
        ] {
            assert_eq!(service_id(raw), None, "{raw}");
        }
    }
}
