//! Observations belong to one Running value, never a service ID across launches.
use super::Runtime;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use std::{collections::VecDeque, time::Duration};

#[derive(Default)]
pub(crate) struct History(VecDeque<(i64, bool, u64)>);

impl History {
    pub(crate) fn record(&mut self, at: DateTime<Utc>, passed: bool, duration: Duration) {
        if self.0.len() == 60 {
            self.0.pop_front();
        }
        self.0.push_back((
            at.timestamp_millis(),
            passed,
            ((duration.as_micros() + 500) / 1000).min(u64::MAX.into()) as u64,
        ));
    }
    fn samples(&self, now: i64) -> Vec<Value> {
        let mut rows = self
            .0
            .iter()
            .filter(|(at, ..)| (now - 900_000..=now).contains(at))
            .collect::<Vec<_>>();
        rows.sort_by_key(|row| row.0);
        rows.into_iter().map(|&(at,passed,ms)|json!({
            "at":DateTime::from_timestamp_millis(at).unwrap().to_rfc3339_opts(SecondsFormat::Millis,true),
            "passed":passed,"durationMs":ms
        })).collect()
    }
}

fn configured(m: &Value) -> bool {
    if m["enabled"] == false {
        return false;
    }
    let singular = m["healthcheck"].is_object();
    if let Some(checks) = m["healthchecks"].as_array()
        && !checks.is_empty()
        && (m["role"] != "provider" || singular)
    {
        return checks.iter().any(|c| c["type"] == "http");
    }
    singular && m["healthcheck"]["type"] == "http"
}
impl Runtime {
    /// The read path never triggers lifecycle status or network I/O.
    pub fn http_history_row(&self, id: &str, now: DateTime<Utc>) -> Option<Value> {
        let configured = configured(self.inventory.services.get(id)?);
        let samples = if configured {
            self.live
                .get(id)
                .map(|r| r.http_history.samples(now.timestamp_millis()))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        Some(
            json!({"serviceId":id,"state":if configured {"configured"} else {"not_configured"},"samples":samples}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_window_rounding_and_clock_movement() {
        let mut h = History::default();
        let mut push = |ms, passed| {
            h.record(
                DateTime::from_timestamp_millis(ms).unwrap(),
                passed,
                Duration::from_micros(1500),
            )
        };
        for i in 0..61 {
            push(i, true);
        }
        assert_eq!(h.samples(60).len(), 60);
        assert_eq!(h.samples(60)[0]["at"], "1970-01-01T00:00:00.001Z");
        assert_eq!(h.samples(900060).len(), 1);
        assert!(h.samples(900061).is_empty());
        h.record(
            DateTime::from_timestamp_millis(3).unwrap(),
            false,
            Duration::from_micros(1499),
        );
        let rows = h.samples(3);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["durationMs"], 2);
        assert_eq!(rows[2]["passed"], false);
        assert_eq!(rows[2]["durationMs"], 1);
        assert!(History::default().samples(3).is_empty());
    }
    #[test]
    fn effective_declaration_order() {
        let http = json!({"type":"http"});
        assert!(configured(&json!({"healthcheck":http})));
        assert!(configured(
            &json!({"healthchecks":[{"type":"process"},http]})
        ));
        assert!(!configured(&json!({"enabled":false,"healthcheck":http})));
        assert!(!configured(
            &json!({"healthcheck":http,"healthchecks":[{"type":"process"}]})
        ));
        assert!(!configured(
            &json!({"role":"provider","healthchecks":[http]})
        ));
        assert!(configured(
            &json!({"role":"provider","healthcheck":http,"healthchecks":[http]})
        ));
    }
}
