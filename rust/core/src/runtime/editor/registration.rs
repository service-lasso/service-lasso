//! A published service definition is not an installed or started service.
//! Persist the claim before publication. An interrupted claim is never dispatched again.
use super::*;
use chrono::{SecondsFormat, Utc};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistrationClaim<S = registration_source::Selection> {
    pub actor: String,
    pub fingerprint: String,
    pub operation: String,
    pub service: String,
    pub selection: S,
}
use crate::packages::Resolved;
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum Source {
    Direct(registration_source::Selection),
    Catalog(Archive),
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Archive {
    package_id: String,
    source: String,
    version: String,
    asset_name: String,
    sha256: String,
    service_id: String,
    service_version: String,
}
impl Source {
    fn valid(&self, id: &str) -> bool {
        match self {
            Self::Direct(s) => s.approved(),
            Self::Catalog(a) => {
                a.service_id == id
                    && hex(&a.sha256)
                    && a.source
                        .strip_prefix("service-lasso/")
                        .is_some_and(|r| !r.starts_with('@') && part(r).is_ok())
                    && [&a.package_id, &a.version, &a.asset_name]
                        .iter()
                        .all(|s| part(s).is_ok())
                    && a.asset_name.to_ascii_lowercase().ends_with(".zip")
                    && !a.service_version.trim().is_empty()
                    && a.service_version.len() <= 128
            }
        }
    }
}
impl<S> RegistrationClaim<S> {
    fn with_source(self, selection: Source) -> RegistrationClaim<Source> {
        RegistrationClaim {
            actor: self.actor,
            fingerprint: self.fingerprint,
            operation: self.operation,
            service: self.service,
            selection,
        }
    }
}
use lasso_catalog::registration as registration_source;
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    claim: RegistrationClaim<Source>,
    created: i64,
    completed: Option<i64>,
}
impl Entry {
    fn operation(&self) -> V {
        let stamp = |ms| {
            chrono::DateTime::from_timestamp_millis(ms)
                .unwrap()
                .to_rfc3339_opts(SecondsFormat::Millis, true)
        };
        let updated = self.completed.unwrap_or(self.created);
        let status = if self.completed.is_some() {
            "succeeded"
        } else {
            "unknown_after_crash"
        };
        let c = &self.claim;
        json!({"operationId":c.operation,"actionId":match c.selection {Source::Direct(_)=>"service_registration",Source::Catalog(_)=>"service_install"},"serviceId":c.service,"targets":[c.service],
            "status":status,"phase":if self.completed.is_some(){"completed"}else{status},"outcome":status,
            "correlationId":format!("service-registration-{}",c.operation),"createdAt":stamp(self.created),
            "updatedAt":stamp(updated),"expiresAt":stamp(updated+86_400_000),"cancellationSupported":false})
    }
}
pub(super) fn validate(entries: &BTreeMap<String, Entry>) -> Result<()> {
    ensure!(entries.len() <= 128, "registration capacity");
    let mut seen = BTreeSet::new();
    for (key, e) in entries {
        let c = &e.claim;
        part(&c.service)?;
        ensure!(
            hex(key)
                && hex(&c.fingerprint)
                && c.actor.strip_prefix("slrc_").is_some_and(hex)
                && c.operation
                    .strip_prefix(match c.selection {
                        Source::Direct(_) => "sro_",
                        Source::Catalog(_) => "mcp-operation-",
                    })
                    .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                && seen.insert(&c.operation)
                && c.selection.valid(&c.service)
                && (0..253_402_214_400_000).contains(&e.created)
                && e.completed
                    .is_none_or(|ms| (e.created..253_402_214_400_000).contains(&ms)),
            "invalid registration receipt"
        );
    }
    Ok(())
}

impl Runtime {
    pub fn registration_ready(&self) -> bool {
        !self.blocked
            && self
                .editor
                .as_ref()
                .is_some_and(|e| e.state.pending.is_none() && e.state.registrations.len() < 128)
            && self.live.is_empty()
            && self.retry.is_empty()
            && self.saved.desired.is_empty()
            && self.saved.owners.is_empty()
    }
    pub fn registration_operation(&self, actor: &str, operation: &str) -> Option<V> {
        self.editor
            .as_ref()?
            .state
            .registrations
            .values()
            .find(|e| e.claim.actor == actor && e.claim.operation == operation)
            .map(Entry::operation)
    }
    pub fn registration_replay(
        &self,
        key: &str,
        actor: &str,
        fingerprint: &str,
    ) -> Result<Option<V>> {
        let Some(e) = self
            .editor
            .as_ref()
            .and_then(|e| e.state.registrations.get(key))
        else {
            return Ok(None);
        };
        ensure!(
            e.claim.actor == actor && e.claim.fingerprint == fingerprint,
            "registration conflict"
        );
        Ok(Some(e.operation()))
    }
    fn registration_inventory(
        &self,
        selection: &registration_source::Selection,
        bytes: &[u8],
    ) -> Result<(String, Inventory)> {
        let value = lasso_state::decode_bounded_json(bytes)?;
        ensure!(
            catalog(selection.verify(bytes))? == value,
            "manifest validation disagreement"
        );
        self.publication_inventory(value)
    }
    pub fn package_target(&self, resolved: &Resolved) -> Result<String> {
        let bytes = catalog(resolved.package.read("service.json"))?;
        let (id, _) = self.publication_inventory(lasso_state::decode_bounded_json(&bytes)?)?;
        ensure!(
            resolved.selection["serviceId"] == id
                && resolved.selection["sha256"] == resolved.package.digest(),
            "package identity changed"
        );
        for file in resolved.package.files().filter(|f| *f != "service.json") {
            ensure!(
                file.split('/').count() <= 32
                    && file.split('/').all(|p| !p.starts_with('@')
                        && part(p).is_ok()
                        && !p.eq_ignore_ascii_case("service.pending.json")),
                "unsafe companion path"
            );
        }
        Ok(id)
    }
    pub fn package_service(&self, package: &str, repo: &str) -> Option<&V> {
        let prior = self.editor.as_ref().and_then(|e| {
            e.state
                .registrations
                .values()
                .filter(|v| {
                    v.completed.is_some()
                        && matches!(&v.claim.selection,Source::Catalog(a) if a.package_id==package)
                })
                .max_by_key(|v| v.completed)
                .map(|v| v.claim.service.as_str())
        });
        self.inventory
            .services
            .get(prior.unwrap_or(package))
            .or_else(|| {
                let mut matching = self
                    .inventory
                    .services
                    .values()
                    .filter(|v| v["artifact"]["source"]["repo"] == repo);
                let value = matching.next()?;
                matching.next().is_none().then_some(value)
            })
    }
    fn publication_inventory(&self, value: V) -> Result<(String, Inventory)> {
        ensure!(
            self.registration_ready(),
            "writable stopped catalog required"
        );
        self.validate_current()?;
        let id = value["id"].as_str().context("missing target")?.to_owned();
        part(&id)?;
        ensure!(
            value["name"].as_str().is_some_and(|s| !s.is_empty())
                && value.get("enabled").is_none_or(V::is_boolean)
                && self.inventory.services.len() < 1000
                && fs::read_dir(&self.inventory.root)?
                    .all(|e| e
                        .is_ok_and(|e| !e.file_name().to_string_lossy().eq_ignore_ascii_case(&id))),
            "invalid manifest or occupied destination"
        );
        let next = self.projected_inventory(&id, value, true)?;
        ensure!(
            next.services
                .values()
                .map(|v| v.to_string().len())
                .sum::<usize>()
                <= 4194304,
            "catalog capacity"
        );
        next.verify_lock()?;
        Ok((id, next))
    }
    pub fn registration_target(
        &self,
        selection: &registration_source::Selection,
        bytes: &[u8],
    ) -> Result<String> {
        Ok(self.registration_inventory(selection, bytes)?.0)
    }
    pub fn register_manifest(
        &mut self,
        expected: u64,
        key: &str,
        claim: RegistrationClaim,
        bytes: &[u8],
    ) -> Result<V> {
        if let Some(prior) = self.registration_replay(key, &claim.actor, &claim.fingerprint)? {
            return Ok(prior);
        }
        ensure!(self.revision == expected, "stale registration");
        let (id, inventory) = self.registration_inventory(&claim.selection, bytes)?;
        let source = Source::Direct(claim.selection.clone());
        self.publish_registration(key, claim.with_source(source), bytes, id, inventory, None)
    }
    pub fn register_package(
        &mut self,
        expected: u64,
        key: &str,
        claim: RegistrationClaim<&Resolved>,
    ) -> Result<V> {
        if let Some(prior) = self.registration_replay(key, &claim.actor, &claim.fingerprint)? {
            return Ok(prior);
        }
        ensure!(self.revision == expected, "stale registration");
        let r = claim.selection;
        let archive: Archive = serde_json::from_value(r.selection.clone())?;
        ensure!(
            self.package_service(&archive.package_id, &archive.source)
                .is_none(),
            "already registered"
        );
        let id = self.package_target(r)?;
        let bytes = catalog(r.package.read("service.json"))?;
        let (_, inventory) =
            self.publication_inventory(lasso_state::decode_bounded_json(&bytes)?)?;
        self.publish_registration(
            key,
            claim.with_source(Source::Catalog(archive)),
            &bytes,
            id,
            inventory,
            Some(&r.package),
        )
    }
    fn publish_registration(
        &mut self,
        key: &str,
        claim: RegistrationClaim<Source>,
        bytes: &[u8],
        id: String,
        inventory: Inventory,
        package: Option<&crate::packages::Package>,
    ) -> Result<V> {
        self.broker_effect_allowed()?;
        ensure!(id == claim.service, "service identity changed");
        let mut state = self.editor.as_ref().unwrap().state.clone();
        state.registrations.insert(
            key.into(),
            Entry {
                claim,
                created: Utc::now().timestamp_millis(),
                completed: None,
            },
        );
        validate(&state.registrations)?;
        ensure!(
            serde_json::to_vec(&state)?.len() <= 122880
                && self.operations_fit(&self.operations()?.unwrap_or(json!({})), 8192)?,
            "publication capacity"
        );
        let transaction = (|| -> Result<V> {
            self.editor.as_mut().unwrap().save(state.clone())?;
            (self.observer)("registration_prepared");
            let workspace = &self.editor.as_ref().unwrap().workspace;
            if let Some(pkg) = package {
                workspace.catalog_register_files(
                    &id,
                    bytes,
                    pkg.files()
                        .filter(|path| *path != "service.json")
                        .map(|path| {
                            pkg.read(path)
                                .map(|data| (path, data))
                                .map_err(|_| lasso_state::Error::Corrupt)
                        }),
                )?;
            } else {
                workspace.catalog_register(&id, bytes)?;
            }
            (self.observer)("registration_published");
            self.inventory = inventory;
            self.validate_current()?;
            self.order = self.inventory.graph.global().map_err(anyhow::Error::msg)?;
            self.saved.digest = self.inventory.digest.clone();
            self.persist("service_registered", None)?;
            (self.observer)("registration_committed");
            let entry = state.registrations.get_mut(key).unwrap();
            entry.completed = Some(Utc::now().timestamp_millis().max(entry.created));
            let result = entry.operation();
            self.editor.as_mut().unwrap().save(state)?;
            Ok(result)
        })();
        if transaction.is_err() {
            self.blocked = true;
        }
        transaction
    }
}
