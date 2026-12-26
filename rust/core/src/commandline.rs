//! Platform argument selection. No executable lookup or shell evaluation.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
pub fn select<'a>(manifest: &'a Value, platform: &str) -> Result<Option<&'a str>> {
    let Some(raw) = manifest.get("commandline") else {
        return Ok(None);
    };
    let options = raw.as_object().context("invalid commandline")?;
    ensure!(
        options.len() <= 32
            && options.values().all(|v| v
                .as_str()
                .is_some_and(|s| s.len() <= 32768 && !s.contains('\0'))),
        "invalid platform arguments"
    );
    Ok(options
        .get(platform)
        .or_else(|| options.get("default"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty()))
}
fn whitespace(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}
pub fn parse(line: &str) -> Result<Vec<String>> {
    ensure!(
        line.len() <= 32768 && !line.contains('\0'),
        "invalid commandline length"
    );
    let mut result = Vec::new();
    let mut value = String::new();
    let mut quote = None;
    let mut chars = line.trim_matches(whitespace).chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && quote == Some('"') && matches!(chars.peek(), Some('"' | '\\')) {
            value.push(chars.next().unwrap());
        } else if matches!(c, '\'' | '"') && (quote.is_none() || quote == Some(c)) {
            quote = if quote.is_none() { Some(c) } else { None };
        } else if quote.is_none() && whitespace(c) {
            if !value.is_empty() {
                result.push(std::mem::take(&mut value));
            }
        } else {
            value.push(c);
        }
    }
    ensure!(quote.is_none(), "unterminated commandline quote");
    if !value.is_empty() {
        result.push(value);
    }
    ensure!(result.len() <= 256, "too many command arguments");
    Ok(result)
}
/// A selected platform line owns argv, never the executable authority.
/// The caller still checks the installed native bytes, manifest pin, and
/// literal argument policy before constructing a runnable command.
pub(crate) fn action_arguments(
    action: &Value,
    program: &std::path::Path,
    declared: &Value,
) -> Result<Vec<String>> {
    let mode = action.get("mode");
    if let Some(line) = select(action, crate::manifest::host().0)? {
        ensure!(
            mode.is_none_or(|v| v == "command" || v == "handler") && !line.contains("${"),
            "unsupported direct action"
        );
        let mut words = parse(line)?.into_iter();
        let selected = words.next().context("missing action program")?;
        ensure!(
            std::path::Path::new(&selected).is_absolute()
                && program.as_os_str() == std::ffi::OsStr::new(&selected),
            "action requires pinned absolute program"
        );
        return Ok(words.collect());
    }
    ensure!(
        mode.is_none_or(|v| v == "command"),
        "unsupported action mode"
    );
    ensure!(
        action.get("command").is_none_or(|v| v == declared
            || v.as_str()
                .is_some_and(|s| std::path::Path::new(s) == program)),
        "action requires service executable"
    );
    Ok(action
        .get("args")
        .map(|v| serde_json::from_value(v.clone()))
        .transpose()?
        .unwrap_or_default())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn fail_closed_and_preserve_fallback() {
        for v in [
            json!("bad"),
            json!({"default":false}),
            json!({"unused":"\0"}),
        ] {
            assert!(select(&json!({"commandline":v}), "linux").is_err());
        }
        assert!(parse("'open").is_err());
        assert!(parse(&"x ".repeat(257)).is_err());
        assert!(parse(&"x".repeat(32769)).is_err());
        assert_eq!(
            select(
                &json!({"commandline":{"linux":"","default":"other"}}),
                "linux"
            )
            .unwrap(),
            None
        );
    }
}
