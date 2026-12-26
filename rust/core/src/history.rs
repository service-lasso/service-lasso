//! Compact outcomes committed alongside lifecycle transitions. No command payloads.
use anyhow::{Result, ensure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
use std::collections::{BTreeMap, VecDeque};
pub(crate) const KEY: &str = "service-history-v1";
const LIMIT: usize = 100;
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reason {
    Crashed,
    Unhealthy,
    RestartFailed,
    MaxAttempts,
    Healthy,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    service: String,
    at: String,
    outcome: Outcome,
}
#[derive(Serialize, Deserialize)]
enum Outcome {
    Restart(bool),
    Monitor(Reason),
}
#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct History {
    events: VecDeque<Event>,
    updates: BTreeMap<String, (String, bool)>,
}
fn stamp() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
impl History {
    pub fn load(value: Option<V>) -> Result<Self> {
        let data: Self = value
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default();
        ensure!(
            data.events.len() <= LIMIT && data.updates.len() <= 256,
            "history capacity"
        );
        for id in data
            .events
            .iter()
            .map(|e| &e.service)
            .chain(data.updates.keys())
        {
            super::manifest::part(id)?;
        }
        for time in data
            .events
            .iter()
            .map(|e| &e.at)
            .chain(data.updates.values().map(|v| &v.0))
        {
            ensure!(
                time.len() == 24 && DateTime::parse_from_rfc3339(time).is_ok(),
                "invalid history time"
            );
        }
        Ok(data)
    }
    fn push(&mut self, id: &str, outcome: Outcome) {
        if self.events.len() >= LIMIT {
            self.events.pop_front();
        }
        self.events.push_back(Event {
            service: id.to_owned(),
            at: stamp(),
            outcome,
        });
    }
    pub fn monitor(&mut self, id: &str, reason: Reason) {
        self.push(id, Outcome::Monitor(reason))
    }
    pub fn restart(&mut self, id: &str, ok: bool) {
        self.push(id, Outcome::Restart(ok))
    }
    pub fn update(&mut self, id: &str, ok: bool) {
        if self.updates.len() >= 256
            && !self.updates.contains_key(id)
            && let Some((old, _)) = self.updates.iter().min_by_key(|(_, v)| &v.0)
        {
            self.updates.remove(&old.clone());
        }
        self.updates.insert(id.to_owned(), (stamp(), ok));
    }
    pub fn recovery(&self, id: &str) -> V {
        let events:Vec<_>=self.events.iter().rev().filter(|e|e.service==id).map(|e|{
            let mut row=json!({"kind":"restart","at":e.at,"ok":null,"action":null,"reason":null,"phase":null,"blocked":null,"stepSummary":{"total":0,"failed":0,"timedOut":0}});
            match e.outcome{
                Outcome::Restart(ok)=>row["ok"]=json!(ok),
                Outcome::Monitor(reason)=>{
                    row["kind"]=json!("monitor");
                    row["reason"]=json!(reason);
                    row["action"]=json!(match reason{Reason::MaxAttempts|Reason::RestartFailed=>"skip",Reason::Healthy=>"healthy",_=>"restart"});
                }
            }
            row
        }).collect();
        json!(events)
    }
    pub fn observed_update(&self, id: &str) -> Option<V> {
        self.updates
            .contains_key(id)
            .then(|| self.update_status(id))
    }
    pub fn update_status(&self, id: &str) -> V {
        let (at, ok) = self
            .updates
            .get(id)
            .cloned()
            .unwrap_or_else(|| (stamp(), true));
        json!({"state":if ok{"installed"}else{"failed"},"updatedAt":at,"lastCheck":null,"available":null,"downloadedCandidate":null,"installDeferredAt":null,"failedAt":(!ok).then_some(at)})
    }
    pub fn is_empty(&self) -> bool {
        self.events.is_empty() && self.updates.is_empty()
    }
}
