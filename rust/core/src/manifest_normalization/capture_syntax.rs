use std::collections::BTreeSet;
fn decoded(raw: &[u16]) -> Option<Vec<u16>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] != 92 {
            out.push(raw[i]);
            i += 1;
            continue;
        }
        if raw.get(i + 1) != Some(&117) {
            return None;
        }
        i += 2;
        if raw.get(i) == Some(&123) {
            i += 1;
            let start = i;
            while raw.get(i).is_some_and(|c| *c != 125) {
                i += 1;
            }
            if i == start || i == raw.len() {
                return None;
            }
            let text = String::from_utf16(&raw[start..i]).ok()?;
            let cp = u32::from_str_radix(&text, 16).ok()?;
            let c = char::from_u32(cp)?;
            out.extend(c.encode_utf16(&mut [0; 2]).iter().copied());
            i += 1;
        } else {
            let text = String::from_utf16(raw.get(i..i + 4)?).ok()?;
            out.push(u16::from_str_radix(&text, 16).ok()?);
            i += 4;
        }
    }
    Some(out)
}
pub fn compatible(pattern: &str) -> bool {
    if pattern.len() > 4096 {
        return false;
    }
    let units = pattern.encode_utf16().collect::<Vec<_>>();
    let mut i = 0;
    let mut class = false;
    let mut depth = 0u32;
    let mut groups = 0;
    let mut alternatives = 0;
    let mut names = BTreeSet::new();
    while i < units.len() {
        let c = units[i];
        if c == 92 {
            i += 2;
            continue;
        }
        if class {
            if c == 93 {
                class = false;
            }
            i += 1;
            continue;
        }
        if c == 91 {
            class = true;
        }
        if c == 124 {
            alternatives += 1;
            if alternatives > 128 {
                return false;
            }
        }
        if c == 41 {
            depth = depth.saturating_sub(1);
        }
        if c == 40 {
            groups += 1;
            depth += 1;
            if groups > 128 || depth > 64 {
                return false;
            }
            if units.get(i + 1) == Some(&63) {
                match units.get(i + 2) {
                    Some(58 | 61 | 33) => {}
                    Some(60) if matches!(units.get(i + 3), Some(61 | 33)) => {}
                    Some(60) => {
                        let start = i + 3;
                        let mut end = start;
                        while end < units.len() && units[end] != 62 {
                            end += 1;
                        }
                        if end == units.len() {
                            return false;
                        }
                        let Some(name) = decoded(&units[start..end]) else {
                            return false;
                        };
                        if !names.insert(name) {
                            return false;
                        }
                        i = end;
                    }
                    _ => return false,
                }
            }
        }
        i += 1;
    }
    true
}
