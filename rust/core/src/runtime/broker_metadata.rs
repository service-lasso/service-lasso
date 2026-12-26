//! Match already-public inventory references only. No manifest values or
//! undisclosed selectors cross the owner boundary.
use super::Runtime;
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

fn fields(v: Option<&Value>) -> Option<&[Value]> {
    match v {
        Some(value) if !value.is_null() => Some(value.as_array()?),
        _ => Some(&[]),
    }
}
fn selectors(v: &Value, add: &mut impl FnMut(&str)) -> Option<()> {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$\{([^}]+)\}").unwrap());
    static BROKER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9_-]*\.[A-Za-z0-9_.-]+$").unwrap());
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(^|[_.-])(SECRET|TOKEN|PASSWORD|PASS|KEY|CREDENTIALS?)([_.-]|$)").unwrap()
    });
    match v {
        Value::Null => (),
        Value::Array(items) => {
            for item in items {
                selectors(item, add)?;
            }
        }
        _ => {
            for m in PATTERN.captures_iter(v.as_str()?) {
                let name = m[1].trim();
                if BROKER.is_match(name) || SECRET.is_match(name) {
                    add(name);
                }
            }
        }
    }
    Some(())
}
fn collect(m: &Value, mut add: impl FnMut(&str)) -> Option<()> {
    let broker = &m["broker"];
    if !broker.is_null() && !broker.is_object() {
        return None;
    }
    for import in fields(broker.get("imports"))? {
        let name = import["ref"].as_str()?;
        add(name);
        if let Some(ns) = import.get("namespace") {
            let ns = ns.as_str()?;
            if !ns.trim().is_empty() {
                add(&format!(
                    "{}/{}",
                    ns.trim_end_matches('/'),
                    name.trim_matches('/')
                ));
            }
        }
    }
    for entries in [
        broker.get("exports"),
        broker["writeback"].get("generatedSecrets"),
    ] {
        for item in fields(entries)? {
            add(item["ref"].as_str()?);
            selectors(&item["source"], &mut add)?;
        }
    }
    for env in [&m["env"], &m["globalenv"]] {
        if !env.is_null() {
            for v in env.as_object()?.values() {
                selectors(v, &mut add)?;
            }
        }
    }
    for section in [&m["install"], &m["config"], broker] {
        for file in fields(section.get("files"))? {
            selectors(&file["content"], &mut add)?;
        }
    }
    Some(())
}
impl Runtime {
    pub fn broker_consumers(
        &self,
        refs: &BTreeSet<&str>,
    ) -> Option<BTreeMap<String, BTreeSet<String>>> {
        if refs.len() > 10000
            || self.blocked
            || !self.inventory.services.contains_key("@secretsbroker")
        {
            return None;
        }
        self.validate_current().ok()?;
        let mut result: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut size = 0usize;
        for (id, m) in &self.inventory.services {
            collect(m, |name| {
                if size <= 4194304
                    && refs.contains(name)
                    && result
                        .entry(name.to_string())
                        .or_default()
                        .insert(id.clone())
                {
                    size += id.len() + 3;
                }
            })?;
            if size > 4194304 {
                return None;
            }
        }
        Some(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn match_only_canonical_imports_declared_references_and_actual_selectors() {
        let mut names = BTreeSet::new();
        let m = json!({"broker":{"imports":[{"namespace":"service/example/","ref":"password"}],"exports":[{"ref":"out","source":"${db.user}"}],"writeback":{"generatedSecrets":[{"ref":"gen","source":"${OTHER_KEY}"}]},"files":[{"content":"${foo.key}"}]},"env":{"TOKEN":"PRIVATE","one":["${SQL_PASS}","${ no }"]},"globalenv":{"two":"${ db.main }"},"config":{"files":[{"content":"${cfg.value}"}]},"install":{"files":[{"content":"${init.value}"}]}});
        collect(&m, |s| {
            names.insert(s.to_owned());
        })
        .unwrap();
        assert_eq!(
            names,
            BTreeSet::from(
                [
                    "password",
                    "service/example/password",
                    "out",
                    "db.user",
                    "gen",
                    "OTHER_KEY",
                    "foo.key",
                    "SQL_PASS",
                    "db.main",
                    "cfg.value",
                    "init.value"
                ]
                .map(String::from)
            )
        );
        assert!(collect(&json!({"broker":{"imports":[{}]}}), |_| {}).is_none());
    }
}
