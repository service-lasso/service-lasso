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

// IdentifierName is Unicode even without the regex u flag. Pattern bodies and
// character classes retain UCS-2 syntax. No source text or matching is changed.
pub fn parser_units(pattern: &str) -> Option<Vec<u32>> {
    let units = pattern.encode_utf16().collect::<Vec<_>>();
    let mut groups = Vec::new();
    let mut references = Vec::new();
    let mut class = false;
    let mut i = 0;
    while i < units.len() {
        let capture = !class
            && units[i] == 40
            && units.get(i + 1) == Some(&63)
            && units.get(i + 2) == Some(&60)
            && !matches!(units.get(i + 3), Some(61 | 33));
        let reference = !class
            && units[i] == 92
            && units.get(i + 1) == Some(&107)
            && units.get(i + 2) == Some(&60);
        if capture || reference {
            let start = i + 3;
            let mut end = start;
            while end < units.len() && units[end] != 62 {
                end += 1;
            }
            if end < units.len() {
                if capture {
                    groups.push((start, end));
                } else {
                    references.push((start, end));
                }
                i = end + 1;
                continue;
            }
        }
        if units[i] == 92 {
            i += 2;
            continue;
        }
        if units[i] == 91 && !class {
            class = true;
        } else if units[i] == 93 && class {
            class = false;
        }
        i += 1;
    }
    if !groups.is_empty() {
        groups.extend(references);
    }
    groups.sort_unstable_by_key(|r| r.0);
    let mut out = Vec::new();
    let mut at = 0;
    for (start, end) in groups {
        out.extend(units[at..start].iter().map(|u| u32::from(*u)));
        for c in char::decode_utf16(units[start..end].iter().copied()) {
            out.push(u32::from(c.ok()?));
        }
        at = end;
    }
    out.extend(units[at..].iter().map(|u| u32::from(*u)));
    Some(out)
}
