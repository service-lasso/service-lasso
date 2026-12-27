//! Ordered readiness for owned children. Scheduling never outlives the startup budget.
use super::*;

pub(super) struct Check {
    probe: Option<Health>,
    required: bool,
    attempts: u64,
    delay: Duration,
    interval: Duration,
    timeout: Duration,
}
impl Check {
    pub(super) fn parse(item: &Value, probe: Option<Health>) -> Result<Self> {
        let fields = item.as_object().context("invalid check")?;
        let allowed: &[&str] = match probe {
            None => &[],
            Some(Health::Tcp(_)) => &["port", "host"],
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
    pub(crate) fn record_health(
        &self,
        history: &mut crate::runtime::http_history::History,
    ) -> bool {
        let mut first = true;
        self.checks.iter().all(|c| {
            let primary = matches!(c.probe, Some(Health::Http(..))) && std::mem::take(&mut first);
            if !c.required {
                return true;
            }
            let start = Instant::now();
            let passed = c.probe(start + c.timeout);
            if primary {
                history.record(chrono::Utc::now(), passed, start.elapsed());
            }
            passed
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
