//! Closed native Inbox metadata. No body/action/credential/path is accepted.
#[path = "inbox/review.rs"]
mod review;
use anyhow::{Result, ensure};
use lasso_state::Workspace;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
pub(crate) const DETAILS: &str = "operator-inbox-details-v1";
pub const KEY: &str = "operator-inbox-v1";
const SCHEMA: &str = "service-lasso.native-inbox.v1";
pub(crate) const EPOCH: &str = "service-lasso.native-inbox.lifecycle.v1";
const LIMIT: usize = 1000;
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    System,
    Workflow,
    Service,
    Update,
    Security,
    Help,
    Error,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Severity {
    Info,
    Success,
    Warning,
    Error,
    Critical,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Origin {
    Runtime,
    Service,
    Workflow,
    Updater,
    Broker,
    AdminUi,
    System,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Item {
    #[serde(rename = "t", default, skip_serializing_if = "Option::is_none")]
    created: Option<i64>,
    #[serde(rename = "s", default, skip_serializing_if = "Option::is_none")]
    service: Option<String>,
    #[serde(rename = "type")]
    kind: Kind,
    severity: Severity,
    source: Origin,
    state: ReadState,
    visibility: Visibility,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum ReadState {
    Unread,
    Read,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Visibility {
    Visible,
    Hidden,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Ledger {
    schema_version: String,
    initialized: bool,
    revision: u64,
    capacity_exceeded: bool,
    items: Vec<BTreeMap<String, Item>>,
}
impl Ledger {
    fn fresh() -> Self {
        Self {
            schema_version: SCHEMA.into(),
            initialized: true,
            revision: 0,
            capacity_exceeded: false,
            items: vec![BTreeMap::new(); 4],
        }
    }
    fn len(&self) -> usize {
        self.items.iter().map(BTreeMap::len).sum()
    }
    fn valid(&self) -> bool {
        self.schema_version == SCHEMA
            && self.revision <= 9_007_199_254_740_991
            && self.initialized
            && self.items.len() == 4
            && self.items.iter().flat_map(|b| b.values()).all(|i| {
                i.service.as_deref().is_none_or(review::service_id)
                    && i.created.is_none_or(|n| (0..=253402300799999).contains(&n))
            })
            && self.items.iter().all(|bucket| bucket.len() <= 250)
            && self
                .items
                .iter()
                .flat_map(|bucket| bucket.keys())
                .all(|id| digest(id))
            && self
                .items
                .iter()
                .flat_map(|bucket| bucket.keys())
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                == self.len()
    }
}
fn digest(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}
/// Only an exclusive NEW-root initializer may include this in its first commit.
/// Evaluating the factory neither writes nor confers authority to adopt old state.
pub fn fresh_inbox_document(workspace: &Workspace) -> Result<Value> {
    let snapshot = workspace.snapshot()?;
    ensure!(
        snapshot.generation == 0 && snapshot.documents.is_empty(),
        "fresh owned Inbox initialization required"
    );
    Ok(serde_json::to_value(Ledger::fresh())?)
}
/// A trusted native producer reports only a verified fact, never arbitrary content.
#[derive(Clone, Copy)]
pub enum Fact {
    DiagnosticsCompleted,
    LifecycleFailed,
    HealthUnhealthy,
    HealthRecovered,
    UpdateAvailable,
    UpdateDownloaded,
    UpdateInstalled,
    UpdateFailed,
    AuthDenied,
    BrokerUnavailable,
    WorkflowSucceeded,
    WorkflowFailed,
    WorkflowTimedOut,
}
impl Fact {
    fn item(self) -> Item {
        let (kind, severity, source) = match self {
            Self::DiagnosticsCompleted => (Kind::System, Severity::Success, Origin::Runtime),
            Self::LifecycleFailed | Self::HealthUnhealthy => {
                (Kind::Service, Severity::Error, Origin::Service)
            }
            Self::HealthRecovered => (Kind::Service, Severity::Success, Origin::Service),
            Self::UpdateAvailable => (Kind::Update, Severity::Info, Origin::Updater),
            Self::UpdateDownloaded => (Kind::Update, Severity::Success, Origin::Updater),
            Self::UpdateInstalled => (Kind::Update, Severity::Success, Origin::Updater),
            Self::UpdateFailed => (Kind::Update, Severity::Error, Origin::Updater),
            Self::AuthDenied => (Kind::Security, Severity::Warning, Origin::Runtime),
            Self::BrokerUnavailable => (Kind::Security, Severity::Error, Origin::Broker),
            Self::WorkflowSucceeded => (Kind::Workflow, Severity::Success, Origin::Workflow),
            Self::WorkflowFailed | Self::WorkflowTimedOut => {
                (Kind::Workflow, Severity::Error, Origin::Workflow)
            }
        };
        Item {
            created: Some(chrono::Utc::now().timestamp_millis()),
            service: None,
            kind,
            severity,
            source,
            state: ReadState::Unread,
            visibility: Visibility::Visible,
        }
    }
}
#[derive(Clone, Copy)]
pub enum Transition {
    Read,
    Unread,
    Hide,
    Unhide,
}
/// Invalid/missing sources are retained in the journal and never overwritten.
pub(crate) struct Source {
    ledger: Option<Ledger>,
}
impl Source {
    pub(crate) fn load(value: Option<Value>) -> Self {
        Self {
            ledger: value
                .and_then(|v| serde_json::from_value::<Ledger>(v).ok())
                .filter(Ledger::valid),
        }
    }
    // Older gateways strictly deny unknown fields on each observation.
    // Merge the optional detail index only when every referenced row still
    // has the same immutable identity. Never infer time from the journal.
    pub(crate) fn open(workspace: &Workspace) -> Result<Self> {
        Self::from_documents(workspace.read(KEY)?, workspace.read(DETAILS)?)
    }
    pub(super) fn from_documents(counts: Option<Value>, details: Option<Value>) -> Result<Self> {
        let mut source = Self::load(counts);
        let Some(ledger) = source.ledger.as_mut() else {
            return Ok(source);
        };
        if ledger
            .items
            .iter()
            .flat_map(|bucket| bucket.values())
            .any(|i| i.created.is_some() || i.service.is_some())
        {
            return Ok(Self::load(None));
        }
        if let Some(raw) = details {
            let Ok(mut data) = serde_json::from_value::<
                BTreeMap<String, (i64, Option<String>, Kind, Severity, Origin)>,
            >(raw) else {
                return Ok(Self::load(None));
            };
            if data.is_empty() {
                return Ok(Self::load(None));
            }
            for (id, item) in ledger.items.iter_mut().flatten() {
                if let Some((stamp, service, kind, severity, origin)) = data.remove(id) {
                    if (kind, severity, origin) != (item.kind, item.severity, item.source) {
                        return Ok(Self::load(None));
                    }
                    item.created = Some(stamp);
                    item.service = service;
                }
            }
            if !data.is_empty() || !ledger.valid() {
                return Ok(Self::load(None));
            }
        }
        Ok(source)
    }
    pub(crate) fn records(&self) -> Result<(Option<Value>, Option<Value>)> {
        let Some(mut ledger) = self.ledger.clone() else {
            return Ok((None, None));
        };
        let mut data = BTreeMap::new();
        for (id, item) in ledger.items.iter_mut().flatten() {
            if let Some(stamp) = item.created.take() {
                data.insert(
                    id.clone(),
                    (
                        stamp,
                        item.service.take(),
                        item.kind,
                        item.severity,
                        item.source,
                    ),
                );
            }
        }
        Ok((
            Some(serde_json::to_value(ledger)?),
            if data.is_empty() {
                None
            } else {
                Some(serde_json::to_value(data)?)
            },
        ))
    }
    pub(crate) fn pristine(&self) -> bool {
        self.ledger
            .as_ref()
            .is_some_and(|v| v.revision == 0 && v.len() == 0 && !v.capacity_exceeded)
    }
    pub(crate) fn document(&self) -> Result<Option<Value>> {
        self.ledger
            .as_ref()
            .map(serde_json::to_value)
            .transpose()
            .map_err(Into::into)
    }
    pub(crate) fn available(&self) -> bool {
        self.ledger.as_ref().is_some_and(|v| !v.capacity_exceeded)
    }
    pub(crate) fn admits(&self, count: usize) -> bool {
        self.ledger.as_ref().is_some_and(|v| {
            !v.capacity_exceeded
                && v.len().checked_add(count).is_some_and(|n| n <= LIMIT)
                && v.revision
                    .checked_add(count as u64)
                    .is_some_and(|n| n <= 9_007_199_254_740_991)
        })
    }
    pub(crate) fn record(&mut self, id: &str, fact: Fact) -> Result<bool> {
        self.record_for(id, fact, None)
    }
    pub(crate) fn record_for(
        &mut self,
        id: &str,
        fact: Fact,
        service: Option<&str>,
    ) -> Result<bool> {
        ensure!(digest(id), "invalid Inbox observation identity");
        let Some(ledger) = &mut self.ledger else {
            return Ok(false);
        };
        let mut item = fact.item();
        item.service = service
            .filter(|id| review::service_id(id))
            .map(String::from);
        if let Some(old) = ledger.items.iter().find_map(|bucket| bucket.get(id)) {
            ensure!(
                old.kind == item.kind
                    && old.severity == item.severity
                    && old.source == item.source
                    && (old.created.is_none() || old.service == item.service),
                "Inbox observation identity conflict"
            );
            return Ok(false);
        }
        if ledger.capacity_exceeded {
            return Ok(false);
        }
        let revision = ledger
            .revision
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("Inbox revision exhausted"))?;
        if revision > 9_007_199_254_740_991 {
            ledger.capacity_exceeded = true;
            return Ok(true);
        }
        ledger.revision = revision;
        if ledger.len() == LIMIT {
            ledger.capacity_exceeded = true;
            return Ok(true);
        }
        ledger
            .items
            .iter_mut()
            .find(|bucket| bucket.len() < 250)
            .unwrap()
            .insert(id.into(), item);
        Ok(true)
    }
    pub(crate) fn transition(&mut self, id: &str, action: Transition) -> Result<bool> {
        ensure!(self.available() && digest(id), "Inbox source unavailable");
        let ledger = self.ledger.as_mut().unwrap();
        let item = ledger
            .items
            .iter_mut()
            .find_map(|bucket| bucket.get_mut(id))
            .ok_or_else(|| anyhow::anyhow!("unknown Inbox observation"))?;
        let mut next = item.clone();
        match action {
            Transition::Read => next.state = ReadState::Read,
            Transition::Unread => next.state = ReadState::Unread,
            Transition::Hide => next.visibility = Visibility::Hidden,
            Transition::Unhide => next.visibility = Visibility::Visible,
        }
        if next == *item {
            return Ok(false);
        }
        let revision = ledger
            .revision
            .checked_add(1)
            .filter(|v| *v <= 9_007_199_254_740_991)
            .ok_or_else(|| anyhow::anyhow!("Inbox revision exhausted"))?;
        *item = next;
        ledger.revision = revision;
        Ok(true)
    }
    pub(crate) fn counts(&self) -> Result<Value> {
        ensure!(self.available(), "Inbox source unavailable");
        let ledger = self.ledger.as_ref().unwrap();
        let mut counts = json!({"total":ledger.len(),"unread":0,"read":0,"visible":0,"hidden":0,
            "byType":{"system":0,"workflow":0,"service":0,"update":0,"security":0,"help":0,"error":0},
            "bySeverity":{"info":0,"success":0,"warning":0,"error":0,"critical":0},
            "bySource":{"runtime":0,"service":0,"workflow":0,"updater":0,"broker":0,"admin-ui":0,"system":0},
            "byFilter":{"all":0,"unread":0,"updates":0,"system":0,"workflow":0,"service":0,"errors":0,"hidden":0}});
        fn inc(v: &mut Value, key: &str) {
            let n = v[key].as_u64().unwrap();
            v[key] = json!(n + 1);
        }
        for item in ledger.items.iter().flat_map(|bucket| bucket.values()) {
            let kind = serde_json::to_value(item.kind)?
                .as_str()
                .unwrap()
                .to_owned();
            let severity = serde_json::to_value(item.severity)?
                .as_str()
                .unwrap()
                .to_owned();
            let source = serde_json::to_value(item.source)?
                .as_str()
                .unwrap()
                .to_owned();
            inc(&mut counts["byType"], &kind);
            inc(&mut counts["bySeverity"], &severity);
            inc(&mut counts["bySource"], &source);
            let unread = item.state == ReadState::Unread;
            inc(&mut counts, if unread { "unread" } else { "read" });
            if item.visibility == Visibility::Hidden {
                inc(&mut counts, "hidden");
                inc(&mut counts["byFilter"], "hidden");
                continue;
            }
            inc(&mut counts, "visible");
            inc(&mut counts["byFilter"], "all");
            if unread {
                inc(&mut counts["byFilter"], "unread");
            }
            match item.kind {
                Kind::Update => inc(&mut counts["byFilter"], "updates"),
                Kind::System | Kind::Workflow | Kind::Service => {
                    inc(&mut counts["byFilter"], &kind)
                }
                _ => (),
            }
            if item.kind == Kind::Error
                || matches!(item.severity, Severity::Error | Severity::Critical)
            {
                inc(&mut counts["byFilter"], "errors");
            }
        }
        Ok(json!({"inbox":{"counts":counts}}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture_workspace(dir: &tempfile::TempDir) -> std::path::PathBuf {
        let parent = dir.path();
        // macOS tempfile paths can use /var's alias. Resolve only the existing
        // generated parent, before creating the strictly checked workspace.
        #[cfg(target_os = "macos")]
        let parent = parent.canonicalize().unwrap();
        parent.join("workspace")
    }
    fn source() -> Source {
        Source::load(Some(serde_json::to_value(Ledger::fresh()).unwrap()))
    }
    #[test]
    fn rollback_keeps_count_shape_and_rejects_orphaned_details() {
        use lasso_state::Change;
        let dir = tempfile::tempdir().unwrap();
        let mut w = lasso_state::create_private_workspace(dir.path().join("workspace")).unwrap();
        let mut current = source();
        let id = "b".repeat(64);
        current.record(&id, Fact::LifecycleFailed).unwrap();
        let (counts, details) = current.records().unwrap();
        let counts = counts.unwrap();
        let row = counts["items"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|bucket| bucket.get(&id))
            .unwrap();
        assert_eq!(row.as_object().unwrap().len(), 5);
        assert!(row.get("s").is_none() && row.get("t").is_none());
        w.commit(
            0,
            vec![
                Change::put(KEY, counts.clone()),
                Change::put(DETAILS, details.unwrap()),
            ],
        )
        .unwrap();
        assert_eq!(
            Source::open(&w).unwrap().rows().unwrap(),
            current.rows().unwrap()
        );
        let mut old = Source::load(Some(counts));
        old.record(&"c".repeat(64), Fact::UpdateInstalled).unwrap();
        w.commit(1, vec![Change::put(KEY, old.records().unwrap().0.unwrap())])
            .unwrap();
        let reopened = Source::open(&w).unwrap();
        assert!(reopened.counts().is_ok());
        assert!(reopened.rows().is_err());
        w.commit(
            2,
            vec![Change::put(KEY, source().document().unwrap().unwrap())],
        )
        .unwrap();
        assert!(Source::open(&w).unwrap().counts().is_err());
    }
    #[test]
    fn explicit_fresh_factory_and_invalid_sources() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspace = lasso_state::create_private_workspace(fixture_workspace(&dir)).unwrap();
        let doc = fresh_inbox_document(&workspace).unwrap();
        assert_eq!(workspace.generation().unwrap(), 0);
        assert_eq!(
            Source::load(Some(doc.clone())).counts().unwrap()["inbox"]["counts"]["total"],
            0
        );
        workspace
            .commit(0, vec![lasso_state::Change::put(KEY, doc.clone())])
            .unwrap();
        assert!(fresh_inbox_document(&workspace).is_err());
        for value in [
            None,
            Some(json!(false)),
            Some(json!({"schemaVersion":"foreign"})),
            Some({
                let mut v = doc.clone();
                v["initialized"] = json!(false);
                v
            }),
            Some({
                let mut v = doc.clone();
                v["raw"] = json!("PRIVATE_CANARY");
                v
            }),
            Some({
                let mut v = doc.clone();
                v["revision"] = json!(u64::MAX);
                v
            }),
        ] {
            assert!(Source::load(value).counts().is_err());
        }
    }
    #[test]
    fn replay_preserves_read_visibility_and_hidden_error_filters() {
        let mut s = source();
        let id = "a".repeat(64);
        assert!(s.record(&id, Fact::LifecycleFailed).unwrap());
        assert!(s.transition(&id, Transition::Read).unwrap());
        assert!(s.transition(&id, Transition::Hide).unwrap());
        let before = s.document().unwrap();
        assert!(!s.record(&id, Fact::LifecycleFailed).unwrap());
        assert_eq!(s.document().unwrap(), before);
        let counts = s.counts().unwrap();
        let c = &counts["inbox"]["counts"];
        assert_eq!(c["total"], 1);
        assert_eq!(c["read"], 1);
        assert_eq!(c["hidden"], 1);
        assert_eq!(c["byType"]["service"], 1);
        assert_eq!(c["byFilter"]["all"], 0);
        assert_eq!(c["byFilter"]["errors"], 0);
        assert!(s.record(&id, Fact::AuthDenied).is_err());
        assert_eq!(s.document().unwrap(), before);
        s.transition(&id, Transition::Unhide).unwrap();
        s.transition(&id, Transition::Unread).unwrap();
        assert_eq!(
            s.counts().unwrap()["inbox"]["counts"]["byFilter"]["errors"],
            1
        );
        let public = s.counts().unwrap().to_string();
        assert!(!public.contains(&id));
        assert!(!public.contains("items"));
    }
    #[test]
    fn capacity_shards_round_trip_under_real_native_quotas() {
        let mut s = source();
        for i in 0..LIMIT {
            s.record(&format!("{i:064x}"), Fact::LifecycleFailed)
                .unwrap();
        }
        assert_eq!(s.counts().unwrap()["inbox"]["counts"]["total"], 1000);
        let dir = tempfile::tempdir().unwrap();
        let root = fixture_workspace(&dir);
        let mut workspace = lasso_state::create_private_workspace(&root).unwrap();
        workspace
            .commit(
                0,
                vec![lasso_state::Change::put(
                    KEY,
                    s.document().unwrap().unwrap(),
                )],
            )
            .unwrap();
        drop(workspace);
        let workspace = Workspace::open(&root).unwrap();
        assert_eq!(
            Source::load(workspace.read(KEY).unwrap()).counts().unwrap()["inbox"]["counts"]["total"],
            1000
        );
        s.record(&format!("{:064x}", LIMIT), Fact::LifecycleFailed)
            .unwrap();
        assert!(s.counts().is_err());
        assert!(Source::load(s.document().unwrap()).counts().is_err());
        let mut duplicate = source().document().unwrap().unwrap();
        let item = serde_json::to_value(Fact::AuthDenied.item()).unwrap();
        duplicate["items"][0]["a".repeat(64)] = item.clone();
        duplicate["items"][1]["a".repeat(64)] = item;
        assert!(Source::load(Some(duplicate)).counts().is_err());
    }
    #[test]
    fn exhausted_transition_does_not_mutate() {
        let mut s = source();
        let id = "f".repeat(64);
        s.record(&id, Fact::AuthDenied).unwrap();
        s.ledger.as_mut().unwrap().revision = 9_007_199_254_740_991;
        let before = s.document().unwrap();
        assert!(s.transition(&id, Transition::Read).is_err());
        assert_eq!(s.document().unwrap(), before);
    }
}
