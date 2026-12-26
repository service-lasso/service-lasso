//! Bounded projections for diagnostics. No filesystem or log-path authority.
use anyhow::{Result, ensure};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::sync::LazyLock;

const MASK: &str = "[REDACTED]";
const LIMIT: usize = 1 << 20;
const SPACE: &str = r"\t\n\x0b\x0c\r \u{00a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";
static KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i-u:api[_-]?key|auth|bearer|cookie|credential|env|key|password|private|secret|token)",
    )
    .unwrap()
});
static START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("-----BEGIN [A-Z ]*PRIVATE KEY-----").unwrap());
static END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("-----END [A-Z ]*PRIVATE KEY-----").unwrap());
static RULES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        format!(r"Bearer[{SPACE}]+[A-Za-z0-9._~+/-]{{12,}}"),
        format!(r"https?://[^{SPACE}/:]+:[^{SPACE}/@]{{6,}}@"),
        "AKIA[0-9A-Z]{16}".into(),
        "gh[pousr]_[A-Za-z0-9_]{20,}".into(),
        "SERVICE_LASSO_FAKE_SECRET_SENTINEL_[A-Z_]+_DO_NOT_USE".into(),
    ]
    .map(|p| Regex::new(&p).unwrap())
    .into()
});
fn mask(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(begin) = START.find(rest) {
        out.push_str(&rest[..begin.start()]);
        out.push_str(MASK);
        rest = &rest[begin.end()..];
        let Some(end) = END.find(rest) else {
            rest = "";
            break;
        };
        rest = &rest[end.end()..];
    }
    out.push_str(rest);
    for rule in RULES.iter() {
        if let std::borrow::Cow::Owned(value) = rule.replace_all(&out, MASK) {
            out = value;
        }
    }
    out
}

fn visit(input: &mut Value, key: &str, depth: usize) -> Result<()> {
    ensure!(depth <= 64, "diagnostics depth");
    if input.is_null() {
        return Ok(());
    }
    if KEY.is_match(key) {
        if let Value::Array(rows) = input {
            rows.fill(Value::from(MASK));
        } else {
            *input = Value::from(MASK)
        }
    } else {
        match input {
            Value::String(s) => *s = mask(s),
            Value::Array(rows) => {
                for row in rows {
                    visit(row, "", depth + 1)?
                }
            }
            Value::Object(map) => {
                for (name, v) in map {
                    visit(v, name, depth + 1)?
                }
            }
            _ => {}
        }
    }
    Ok(())
}
struct Budget(usize);
impl std::io::Write for Budget {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(buf.len())
            .ok_or_else(|| std::io::Error::other("diagnostics limit"))?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// Bound traversal before serialization, even for fields masked as a whole.
// One iterator per level avoids a stack proportional to container width.
fn preflight(input: &Value) -> Result<()> {
    let mut stack: Vec<Box<dyn Iterator<Item = &Value> + '_>> =
        vec![Box::new(std::iter::once(input))];
    let mut remaining = LIMIT;
    while let Some(iter) = stack.last_mut() {
        let Some(value) = iter.next() else {
            stack.pop();
            continue;
        };
        ensure!(stack.len() <= 65, "diagnostics depth");
        ensure!(remaining > 0, "diagnostics input");
        remaining -= 1;
        match value {
            Value::Array(a) => {
                ensure!(a.len() <= remaining, "diagnostics input");
                stack.push(Box::new(a.iter()));
            }
            Value::Object(o) => {
                ensure!(o.len() <= remaining, "diagnostics input");
                for k in o.keys() {
                    ensure!(k.len() <= remaining, "diagnostics input");
                    remaining -= k.len();
                }
                stack.push(Box::new(o.values()));
            }
            Value::String(s) => {
                ensure!(s.len() <= remaining, "diagnostics input");
                remaining -= s.len();
            }
            _ => {}
        }
    }
    serde_json::to_writer(Budget(LIMIT), input)?;
    Ok(())
}

/// Borrow the source so rejection never recursively drops a deep input.
pub fn redact(input: &Value) -> Result<Value> {
    preflight(input)?;
    let mut output = input.clone();
    visit(&mut output, "", 0)?;
    serde_json::to_writer(Budget(LIMIT), &output)?;
    Ok(output)
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Excerpt {
    pub total_lines: usize,
    pub lines: Vec<String>,
}

/// Scan from the beginning so clipping cannot expose the middle of a PEM block.
pub fn excerpt(text: &str) -> Result<Excerpt> {
    ensure!(text.len() <= LIMIT, "diagnostics log");
    let mut tail = std::collections::VecDeque::with_capacity(40);
    let mut total_lines = 0;
    let mut inside = false;
    for line in text.lines() {
        if line
            .trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
            .is_empty()
        {
            continue;
        }
        total_lines += 1;
        let hidden = inside || START.is_match(line) || END.is_match(line);
        if hidden {
            let mut rest = line;
            while !rest.is_empty() {
                let Some(marker) = (if inside { &END } else { &START }).find(rest) else {
                    break;
                };
                inside = !inside;
                rest = &rest[marker.end()..];
            }
        }
        if tail.len() == 40 {
            tail.pop_front();
        }
        tail.push_back(if hidden { MASK } else { line });
    }
    let result = Excerpt {
        total_lines,
        lines: tail.into_iter().map(mask).collect(),
    };
    ensure!(
        serde_json::to_vec(&result)?.len() <= LIMIT,
        "diagnostics excerpt"
    );
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuse_limits() {
        assert!(excerpt(&"x".repeat(LIMIT + 1)).is_err());
        assert!(redact(&Value::String("x".repeat(LIMIT))).is_err());
        let boundary = (0..64).fold(Value::Null, |v, _| Value::Array(vec![v]));
        assert!(redact(&boundary).is_ok());
        assert!(redact(&serde_json::json!({"token":boundary})).is_err());
        let nested = (0..65).fold(Value::Null, |v, _| Value::Array(vec![v]));
        assert!(redact(&nested).is_err());
        let large = serde_json::json!({"token":vec![false;95000]});
        assert!(redact(&large).is_err());
    }
    #[test]
    fn private_tail() {
        let log = format!(
            "before\n-----BEGIN RSA PRIVATE KEY-----\n{}-----END RSA PRIVATE KEY-----\nafter",
            "hidden\n".repeat(50)
        );
        let result = excerpt(&log).unwrap();
        assert_eq!(result.total_lines, 54);
        assert_eq!(result.lines.len(), 40);
        assert!(result.lines[..39].iter().all(|s| s == MASK));
        assert_eq!(result.lines[39], "after");
        assert_eq!(
            excerpt("-----BEGIN PRIVATE KEY-----\nbody").unwrap().lines,
            [MASK, MASK]
        );
    }
}
