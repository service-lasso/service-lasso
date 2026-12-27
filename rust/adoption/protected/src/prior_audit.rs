//! Dated prior-writer files are ordered independently for each audit chain.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::BTreeMap;
const RUNTIME: &str = "workspace/.service-lasso/audit/runtime/";
const SERVICE: &str = "services/protected-demo/.state/audit/";
#[derive(Default)]
pub(super) struct Sources {
    runtime: Chain,
    service: Chain,
}
#[derive(Default)]
struct Chain {
    size: usize,
    files: BTreeMap<String, Vec<u8>>,
}
impl Sources {
    pub(super) fn collect(&mut self, name: &str, bytes: &mut Vec<u8>) -> Result<bool> {
        for (prefix, chain) in [(RUNTIME, &mut self.runtime), (SERVICE, &mut self.service)] {
            if let Some(file) = name.strip_prefix(prefix) {
                let date = file.strip_suffix(".jsonl").context("audit member")?;
                let day =
                    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").context("audit date")?;
                ensure!(day.to_string() == date, "noncanonical day");
                chain.size = chain.size.checked_add(bytes.len()).context("audit size")?;
                ensure!(
                    chain.size <= lasso_audit::MAX_BYTES && bytes.ends_with(b"\n"),
                    "audit framing"
                );
                ensure!(
                    chain
                        .files
                        .insert(date.into(), std::mem::take(bytes))
                        .is_none(),
                    "duplicate audit bucket"
                );
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub(super) fn verify(self) -> Result<(Vec<Value>, Vec<Value>)> {
        Ok((
            self.runtime.verify("runtime")?,
            self.service.verify("service:protected-demo")?,
        ))
    }
}
impl Chain {
    fn verify(self, id: &str) -> Result<Vec<Value>> {
        ensure!(!self.files.is_empty(), "missing audit source");
        let mut all = Vec::with_capacity(self.size);
        let mut buckets = Vec::new();
        for (date, bytes) in &self.files {
            let text = std::str::from_utf8(bytes).context("audit encoding")?;
            for line in text.lines() {
                ensure!(
                    !line.trim().is_empty() && buckets.len() < lasso_audit::MAX_EVENTS,
                    "invalid audit line"
                );
                buckets.push(date.as_str());
            }
            all.extend_from_slice(bytes);
        }
        let rows = lasso_audit::verify_protected_reference(std::str::from_utf8(&all)?)?;
        ensure!(
            rows.len() == buckets.len() && !rows.is_empty(),
            "audit row count"
        );
        let mut last = "";
        for (row, date) in rows.iter().zip(buckets) {
            let stamp = row["timestamp"].as_str().context("audit timestamp")?;
            let parsed =
                chrono::DateTime::parse_from_rfc3339(stamp).context("invalid audit timestamp")?;
            ensure!(
                parsed.to_rfc3339_opts(chrono::SecondsFormat::Millis, true) == stamp,
                "audit timestamp format"
            );
            let requested = stamp.get(..10).context("timestamp date")?;
            ensure!(
                row["chainId"] == id && date == last.max(requested),
                "unexpected audit chain or bucket"
            );
            last = date;
        }
        Ok(rows)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn append(text: &str, day: &str, id: &str) -> String {
        let event = json!({"id":id,"timestamp":format!("{day}T01:02:03.004Z"),"source":"native-runtime","action":"service.start","actor":"native-owner","serviceId":"demo","outcome":"success","statusCode":200,"summary":"Started service","reason":null,"correlationId":"operation-1","relatedRevisionId":null,"chainId":"runtime"});
        lasso_audit::plan_append(text, event).unwrap().line.unwrap()
    }
    #[test]
    fn sorts_files_and_preserves_prior_backwards_clock_rule() {
        let a = "2026-12-21";
        let b = "2026-12-23";
        let first = append("", a, "one");
        let second = append(&first, b, "two");
        let third = append(&format!("{first}{second}"), a, "three");
        let build = |second: &str| {
            let mut sources = Sources::default();
            for (day, text) in [(b, second), (a, first.as_str())] {
                sources
                    .collect(
                        &format!("{RUNTIME}{day}.jsonl"),
                        &mut text.as_bytes().to_vec(),
                    )
                    .unwrap();
            }
            sources.runtime
        };
        let tail = format!("{second}{third}");
        build(&tail).verify("runtime").unwrap();
        assert!(build(&tail).verify("service:protected-demo").is_err());
        assert!(build(&third).verify("runtime").is_err());
        assert!(build(&format!("{tail}{third}")).verify("runtime").is_err());
        assert!(
            build(&tail.replace("Started", "Changed"))
                .verify("runtime")
                .is_err()
        );
    }
    #[test]
    fn missing_bad_date_and_partial_record_refuse() {
        assert!(Sources::default().verify().is_err());
        for (name, line) in [
            ("2026-02-29", "{}\n"),
            ("2026-02-01", "{}"),
            ("2026-2-01", "{}\n"),
        ] {
            assert!(
                Sources::default()
                    .collect(
                        &format!("{SERVICE}{name}.jsonl"),
                        &mut line.as_bytes().to_vec()
                    )
                    .is_err()
            );
        }
    }
}
