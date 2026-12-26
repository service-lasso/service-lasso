//! Ordered readiness for owned children. Scheduling never outlives the startup budget.
use super::*;

// ECMAScript trim includes the byte order mark and excludes NEXT LINE.
fn trim(value: &str) -> &str {
    value.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

// These inputs are immutable for the lifetime of the parsed launch config.
// Keep only the decision, never a second copy of the value in probe state.
pub(super) fn variable(
    item: &Value,
    env: &BTreeMap<String, String>,
    declarations: &Value,
) -> Result<Health> {
    let raw = trim(
        item["variable"]
            .as_str()
            .context("missing variable selector")?,
    );
    let key = match raw.strip_prefix("${") {
        Some(inner) => trim(
            inner
                .strip_suffix('}')
                .context("invalid variable selector")?,
        ),
        None => raw,
    };
    static LOCAL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]{0,255}$").unwrap());
    ensure!(
        LOCAL.is_match(key)
            && !key.starts_with("SERVICE_ARTIFACT_")
            && !matches!(key, "SERVICE_LASSO_SECRETS_DIR" | "SERVICE_EXECUTABLE_HOME"),
        "unsupported variable selector"
    );
    // Windows process creation also needs SystemRoot. It is infrastructure,
    // never readiness evidence, even through a chain of manifest aliases.
    let mut pending = vec![key];
    let mut seen = BTreeSet::new();
    while let Some(name) = pending.pop() {
        ensure!(
            !name.eq_ignore_ascii_case("SystemRoot"),
            "unsupported variable selector"
        );
        if seen.insert(name)
            && let Some(value) = declarations[name].as_str()
        {
            pending.extend(
                TOKEN
                    .captures_iter(value)
                    .map(|m| m.get(1).unwrap().as_str()),
            );
        }
    }
    Ok(Health::Variable(
        env.get(key).is_some_and(|v| !trim(v).is_empty()),
    ))
}

pub(super) struct Check {
    probe: Option<Health>,
    required: bool,
    attempts: u64,
    delay: Duration,
    interval: Duration,
    timeout: Duration,
}
pub(super) fn file(item: &Value, root: Option<&Path>) -> Result<Health> {
    let root = root.context("file readiness needs service root")?;
    let raw = item["file"]
        .as_str()
        .context("missing file selector")?
        .trim();
    ensure!(raw.len() <= 1024, "file selector too long");
    let name = if let Some(tail) = raw.strip_prefix("${SERVICE_DATA_PATH}/") {
        format!("data/{tail}")
    } else {
        raw.strip_prefix("${SERVICE_ROOT}/")
            .or_else(|| raw.strip_prefix("${SERVICE_PATH}/"))
            .or_else(|| raw.strip_prefix("./"))
            .unwrap_or(raw)
            .to_owned()
    };
    ensure!(name.split('/').count() <= 16, "deep file selector");
    for segment in name.split('/') {
        ensure!(!segment.starts_with('@'), "invalid file selector");
        part(segment)?;
    }
    Ok(Health::File(root.to_owned(), name))
}

impl Check {
    pub(super) fn parse(item: &Value, probe: Option<Health>) -> Result<Self> {
        let fields = item.as_object().context("invalid check")?;
        let allowed: &[&str] = match probe {
            None => &[],
            Some(Health::Variable(_)) => &["variable"],
            Some(Health::Tcp(_)) => &["port", "host"],
            Some(Health::File(..)) => &["file"],
            Some(Health::Http(..)) => &["url", "expected_status"],
        };
        ensure!(
            fields.keys().all(|k| matches!(
                k.as_str(),
                "id" | "type" | "required" | "interval" | "retries" | "timeout" | "start_period"
            ) || allowed.contains(&k.as_str())),
            "unsupported health field"
        );
        ensure!(
            item.get("id")
                .is_none_or(|v| v.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 256)),
            "invalid check id"
        );
        let number = |name: &str, default: u64, max: u64| -> Result<u64> {
            match item.get(name) {
                None => Ok(default),
                Some(n) => n
                    .as_u64()
                    .filter(|v| *v <= max)
                    .context("invalid health timing"),
            }
        };
        let required = item
            .get("required")
            .map_or(Some(true), Value::as_bool)
            .context("invalid check requirement")?;
        let retries = number("retries", 10, 1024)?.max(1);
        let timeout = number("timeout", 2000, 60000)?;
        ensure!(timeout > 0, "invalid probe deadline");
        Ok(Self {
            probe,
            required,
            attempts: if required { retries } else { 1 },
            delay: Duration::from_millis(number("start_period", 0, 60000)?),
            interval: Duration::from_millis(number("interval", 1000, 60000)?),
            timeout: Duration::from_millis(timeout.min(400)),
        })
    }
    fn probe(&self, end: Instant) -> bool {
        self.probe
            .as_ref()
            .is_none_or(|p| p.check_until(end.min(Instant::now() + self.timeout)))
    }
}
impl Config {
    pub(crate) fn healthy(&self) -> bool {
        self.observe_health(&mut None)
    }
    pub(crate) fn observe_health(&self, observed: &mut Option<(u16, u16)>) -> bool {
        self.checks.iter().all(|c| {
            !c.required
                || c.probe
                    .as_ref()
                    .is_none_or(|p| p.test(Instant::now() + c.timeout, observed).is_ok())
        })
    }
    pub(crate) fn wait_ready(&self, mut running: impl FnMut() -> Result<bool>) -> Result<()> {
        let end = Instant::now() + Duration::from_secs(6);
        let mut wait = |delay: Duration| -> Result<()> {
            let until = Instant::now() + delay;
            loop {
                ensure!(running()?, "early service exit");
                let now = Instant::now();
                ensure!(now < end, "health deadline");
                if now >= until {
                    return Ok(());
                }
                std::thread::sleep((until.min(end) - now).min(Duration::from_millis(50)));
            }
        };
        for check in &self.checks {
            wait(check.delay)?;
            for attempt in 1..=check.attempts {
                if check.probe(end) || !check.required {
                    break;
                }
                ensure!(attempt < check.attempts, "required health check failed");
                wait(check.interval)?;
            }
        }
        wait(Duration::ZERO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn variable_scope_and_presence() {
        assert!(
            variable(
                &json!({"variable":"A"}),
                &BTreeMap::new(),
                &json!({"A":"${B}","B":"${SystemRoot}"})
            )
            .is_err()
        );
        for (selector, ready) in [
            (" A ", true),
            ("${ A }", true),
            ("SERVICE_ID", true),
            ("DB_PORT", true),
            ("HOME", false),
            ("BLANK", false),
            ("NL", true),
            ("a", false),
        ] {
            let cfg = Config::parse(&json!({"id":"demo","ports":{"db":4321},
                "env":{"A":"${SERVICE_ID}","BLANK":" \u{feff}\t","NL":"\u{85}"},
                "healthchecks":[{"type":"variable","variable":selector}]}))
            .unwrap();
            assert_eq!(cfg.healthy(), ready);
        }
        for selector in [
            "",
            "   ",
            "${}",
            "${A",
            "A}",
            "${broker.foo}",
            "SystemRoot",
            "SERVICE_LASSO_SECRETS_DIR",
            "SERVICE_ARTIFACT_ROOT",
            "SERVICE_EXECUTABLE_HOME",
        ] {
            assert!(
                Config::parse(
                    &json!({"id":"demo","healthchecks":[{"type":"variable","variable":selector}]})
                )
                .is_err()
            );
        }
        for check in [
            json!({"type":"variable"}),
            json!({"type":"variable","variable":5}),
            json!({"type":"variable","variable":"A","url":"extra"}),
        ] {
            assert!(Config::parse(&json!({"id":"demo","healthchecks":[check]})).is_err());
        }
    }

    #[test]
    fn invalid_or_unimplemented_options_cannot_be_silently_ignored() {
        for extra in [
            json!({"required":1}),
            json!({"timeout":0}),
            json!({"retries":-1}),
            json!({"interval":"1"}),
            json!({"start_period":60001}),
            json!({"cookies":{}}),
            json!({"retries":1025}),
            json!({"url":"unexpected"}),
        ] {
            let mut item = json!({"type":"process"});
            item.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            assert!(Config::parse(&json!({"id":"demo","healthchecks":[item]})).is_err());
        }
    }
}

#[cfg(test)]
mod file_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn file_readiness_reopens_without_following_links() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let dir = root.join("data");
        fs::create_dir(&dir).unwrap();
        let path = dir.join("ready");
        let probe = |name: &str| {
            Config::with_root(
                &json!({"id":"demo","healthchecks":[{"type":"file","file":name,"interval":10,"retries":4}]}),
                Some(root),
            )
        };
        let cfg = probe("${SERVICE_DATA_PATH}/ready").unwrap();
        assert!(!cfg.healthy());
        let mut ticks = 0;
        cfg.wait_ready(|| {
            ticks += 1;
            if ticks == 3 {
                fs::write(&path, b"")?;
            }
            Ok(true)
        })
        .unwrap();
        assert!(cfg.healthy());
        let alias = root.join("alias");
        fs::hard_link(&path, &alias).unwrap();
        assert!(!cfg.healthy());
        fs::remove_file(&alias).unwrap();
        assert!(cfg.healthy());
        fs::remove_file(&path).unwrap();
        assert!(!cfg.healthy());
        fs::create_dir(&path).unwrap();
        assert!(!cfg.healthy());
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            fs::remove_dir(&path).unwrap();
            fs::write(&alias, b"private").unwrap();
            symlink(&alias, &path).unwrap();
            assert!(!cfg.healthy());
            fs::remove_file(&path).unwrap();
            fs::remove_dir(&dir).unwrap();
            symlink(root, &dir).unwrap();
            assert!(!probe("data/alias").unwrap().healthy());
        }
        for name in [
            "",
            "/tmp/host",
            "../a",
            "a//b",
            "././a",
            "a/..",
            "C:/host",
            "a\\b",
            "a:stream",
            "${HOME}/x",
            "${SERVICE_ROOT}/../a",
            "NUL",
            "data/.state/x",
        ] {
            assert!(probe(name).is_err());
        }
    }
}
