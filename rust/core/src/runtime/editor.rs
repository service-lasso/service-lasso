//! Explicit, private writable catalogs. Ordinary catalog admission never claims one.
use super::*;
mod registration;
pub use registration::RegistrationClaim;
use sha2::{Digest, Sha256};
const DOC: &str = "catalog-editor-v1";
const MARKER: &str = ".native-writable-catalog";
const LIMIT: usize = 32768;
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn safe_document(v: &V) -> bool {
    match v {
        V::Object(o) => o.iter().all(|(k, v)| {
            let k = k.to_ascii_lowercase();
            ![
                "password",
                "pass",
                "key",
                "auth",
                "secret",
                "token",
                "credential",
                "private_key",
                "authorization",
                "cookie",
                "sensitive",
            ]
            .iter()
            .any(|name| k.contains(name))
                && safe_document(v)
        }),
        V::Array(a) => a.iter().all(safe_document),
        V::String(s) => {
            let s = s.to_ascii_lowercase();
            !(s.split_once("://")
                .is_some_and(|(_, tail)| tail.split('/').next().unwrap_or("").contains('@')))
                && ![
                    "-----begin",
                    "bearer ",
                    "password=",
                    "token=",
                    "api_key=",
                    "secret=",
                    "pwd=",
                    "password:",
                    "token:",
                    "secret:",
                    "<password",
                    "<token",
                    "<secret",
                ]
                .iter()
                .any(|name| s.contains(name))
        }
        _ => true,
    }
}
fn document(bytes: &[u8]) -> Result<V> {
    ensure!(bytes.len() <= LIMIT, "unsupported document size");
    let value = lasso_state::decode_bounded_json(bytes)?;
    ensure!(
        value.is_object() && safe_document(&value),
        "unsupported sensitive document"
    );
    Ok(value)
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Backup {
    id: String,
    service: String,
    before: String,
    after: String,
    content: String,
    at: String,
}
impl Backup {
    fn public(&self) -> V {
        json!({"id":self.id,"createdAt":self.at,"actor":"native-owner","reason":null,"path":"service.json","previousHash":self.before,"currentHash":self.after,"validationStatus":"valid","content":self.content})
    }
    fn result(&self) -> V {
        json!({"serviceId":self.service,"fileName":"server.json","path":"service.json","hash":self.after,"savedAt":self.at,"backup":self.public(),"validationStatus":"valid"})
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Receipt {
    fingerprint: String,
    status: u16,
    result: V,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Pending {
    key: String,
    fingerprint: String,
    service: String,
    base: u64,
    before: String,
    after: String,
    old_digest: String,
    new_digest: String,
    content: String,
    result: V,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct State {
    schema: String,
    owner: PathBuf,
    ready: bool,
    backups: Vec<Backup>,
    receipts: BTreeMap<String, Receipt>,
    pending: Option<Pending>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    registrations: BTreeMap<String, registration::Entry>,
}
pub(super) struct Editor {
    workspace: Workspace,
    state: State,
}
impl Editor {
    pub(super) fn immutable(root: &Path) -> Result<()> {
        for path in [root.join(MARKER), root.join(".service-lasso/native-state")] {
            match fs::symlink_metadata(path) {
                Ok(_) => bail!("writable catalog requires explicit admission"),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
    pub(super) fn open(owner: &Path, root: &Path) -> Result<Self> {
        // Do not create native state while probing an ordinary catalog.
        plain(&root.join(MARKER), false)?;
        let workspace = Workspace::open(root)?;
        workspace.catalog_marker(false)?;
        let state: State =
            serde_json::from_value(workspace.read(DOC)?.context("unbound catalog")?)?;
        ensure!(
            state.schema == "service-lasso.writable-catalog.v1"
                && state.ready
                && state.owner == owner.canonicalize()?
                && state.backups.len() <= 128
                && state.receipts.len() <= 128,
            "unbound catalog"
        );
        registration::validate(&state.registrations)?;
        for b in &state.backups {
            part(&b.service)?;
            document(b.content.as_bytes())?;
            ensure!(
                hash(b.content.as_bytes()) == b.before
                    && hex(&b.after)
                    && b.id.len() <= 128
                    && b.id.starts_with("native-")
                    && b.id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                    && chrono::DateTime::parse_from_rfc3339(&b.at).is_ok(),
                "invalid backup"
            );
        }
        for (key, r) in &state.receipts {
            ensure!(
                hex(key)
                    && hex(&r.fingerprint)
                    && ((r.status == 200 && state.backups.iter().any(|b| r.result == b.result()))
                        || (r.status == 409
                            && r.result == json!({"error":"publication_interrupted"}))),
                "invalid editor receipt"
            );
        }
        Ok(Self { workspace, state })
    }
    fn save(&mut self, next: State) -> Result<()> {
        ensure!(
            serde_json::to_vec(&next)?.len() <= 131072,
            "editor capacity"
        );
        let revision = self.workspace.generation()?;
        self.workspace.commit(
            revision,
            vec![Change::put(DOC, serde_json::to_value(&next)?)],
        )?;
        self.state = next;
        Ok(())
    }
    pub(super) fn recover(
        &mut self,
        workspace: &mut Workspace,
        saved: &mut Saved,
        inventory: &Inventory,
    ) -> Result<()> {
        let Some(p) = self.state.pending.clone() else {
            return Ok(());
        };
        ensure!(
            hex(&p.key)
                && hex(&p.fingerprint)
                && hex(&p.before)
                && hex(&p.after)
                && hex(&p.old_digest)
                && hex(&p.new_digest),
            "invalid pending publication"
        );
        part(&p.service)?;
        ensure!(
            hash(p.content.as_bytes()) == p.after
                && document(p.content.as_bytes())?["id"] == p.service
                && safe_document(&p.result),
            "invalid publication"
        );
        ensure!(
            self.state.backups.iter().any(|b| b.service == p.service
                && b.before == p.before
                && b.after == p.after
                && p.result == b.result()),
            "unbound pending backup"
        );
        let actual = hash(&self.workspace.catalog_read(&p.service)?);
        let generation = workspace.generation()?;
        ensure!(
            saved.desired.is_empty() && saved.owners.is_empty(),
            "active pending publication"
        );
        let mut next = self.state.clone();
        let (status, result) = if actual == p.before {
            ensure!(
                generation == p.base
                    && saved.digest == p.old_digest
                    && inventory.digest == p.old_digest,
                "ambiguous unpublished catalog"
            );
            self.workspace
                .catalog_abort_stage(&p.service, p.content.as_bytes())?;
            (409, json!({"error":"publication_interrupted"}))
        } else if actual == p.after {
            ensure!(
                inventory.digest == p.new_digest,
                "divergent published inventory"
            );
            if generation == p.base {
                ensure!(saved.digest == p.old_digest, "divergent native catalog");
                saved.digest = p.new_digest.clone();
                saved.data_paths.remove(&p.service);
                saved.phase = "catalog_document_updated".into();
                saved.pending = None;
                workspace.commit(
                    generation,
                    vec![Change::put(KEY, serde_json::to_value(&saved)?)],
                )?;
            } else {
                ensure!(
                    generation == p.base.checked_add(1).context("generation")?
                        && saved.digest == p.new_digest
                        && saved.phase == "catalog_document_updated",
                    "ambiguous accepted publication"
                );
            }
            (200, p.result)
        } else {
            bail!("ambiguous catalog publication")
        };
        next.pending = None;
        next.receipts.insert(
            p.key,
            Receipt {
                fingerprint: p.fingerprint,
                status,
                result,
            },
        );
        self.save(next)
    }
}
/// Creates only a new directory and requires a fresh native workspace.
pub fn prepare_catalog(source: &Path, destination: &Path, owner: &Path) -> Result<()> {
    ensure!(
        source.is_absolute() && destination.is_absolute() && owner.is_absolute(),
        "absolute paths required"
    );
    plain(owner, true)?;
    for entry in fs::read_dir(owner)? {
        ensure!(
            entry?.file_name() == ".service-lasso",
            "fresh native workspace required"
        );
    }
    let service = owner.join(".service-lasso");
    if service.try_exists()? {
        plain(&service, true)?;
        for entry in fs::read_dir(&service)? {
            ensure!(
                entry?.file_name() == "native-state",
                "fresh native workspace required"
            );
        }
        let state = service.join("native-state");
        if state.try_exists()? {
            plain(&state, true)?;
            for entry in fs::read_dir(state)? {
                ensure!(
                    entry?.file_name() == "lease",
                    "fresh native workspace required"
                );
            }
        }
    }
    let workspace = Workspace::open(owner)?;
    ensure!(
        workspace.snapshot()?.documents.is_empty(),
        "fresh workspace required"
    );
    let inventory = Inventory::load(source)?;
    inventory.verify_lock()?;
    ensure!(
        !destination.starts_with(owner)
            && !owner.starts_with(destination)
            && !destination.starts_with(&inventory.root),
        "overlapping editor roots"
    );
    let mut target = lasso_state::create_private_workspace(destination)?;
    target.catalog_marker(true)?;
    let mut state = State {
        schema: "service-lasso.writable-catalog.v1".into(),
        owner: owner.canonicalize()?,
        ready: false,
        backups: vec![],
        receipts: BTreeMap::new(),
        pending: None,
        registrations: BTreeMap::new(),
    };
    target.commit(
        target.generation()?,
        vec![Change::put(DOC, serde_json::to_value(&state)?)],
    )?;
    for (id, value) in &inventory.services {
        part(id)?;
        validate_policy(value)?;
        let bytes = serde_json::to_vec_pretty(value)?;
        document(&bytes)?;
        target.catalog_create(id, &bytes)?;
    }
    Inventory::load(destination)?
        .graph
        .global()
        .map_err(anyhow::Error::msg)?;
    state.ready = true;
    target.commit(
        target.generation()?,
        vec![Change::put(DOC, serde_json::to_value(state)?)],
    )?;
    Ok(())
}
impl Runtime {
    fn edited_inventory(&self, id: &str, value: V) -> Result<Inventory> {
        let old = &self.inventory.services[id];
        let editable = [
            "name",
            "description",
            "enabled",
            "ports",
            "healthchecks",
            "monitoring",
            "restartPolicy",
            "autostart",
            "env",
            "config",
        ];
        for key in old
            .as_object()
            .context("manifest")?
            .keys()
            .chain(value.as_object().context("manifest")?.keys())
        {
            ensure!(
                editable.contains(&key.as_str()) || old[key] == value[key],
                "immutable launch or authority declaration"
            );
        }
        if old["env"] != value["env"] {
            let keys = |v: &V| {
                v.as_object()
                    .map(|o| o.keys().cloned().collect::<BTreeSet<_>>())
                    .unwrap_or_default()
            };
            ensure!(
                keys(&old["env"]) == keys(&value["env"]),
                "environment declaration change unsupported"
            );
        }
        self.projected_inventory(id, value, false)
    }
    fn projected_inventory(&self, id: &str, value: V, registering: bool) -> Result<Inventory> {
        let mut services = self.inventory.services.clone();
        services.insert(id.into(), value);
        let (platform, arch) = crate::manifest::host();
        let graph: lasso_engine_prototype::Request = serde_json::from_value(
            json!({"schemaVersion":"service-lasso-rust-snapshot.v1","platform":platform,"arch":arch,"services":services.values().collect::<Vec<_>>()}),
        )?;
        graph.validate().map_err(anyhow::Error::msg)?;
        graph.global().map_err(anyhow::Error::msg)?;
        for (id, m) in &services {
            if registering {
                // Registration does not authorize a launch. Retain disabled
                // and exact legacy process-probe declarations in the manifest.
                let mut policy = m.clone();
                if policy["enabled"] == false {
                    policy.as_object_mut().unwrap().remove("enabled");
                }
                if policy["healthcheck"] == json!({"type":"process"}) {
                    policy.as_object_mut().unwrap().remove("healthcheck");
                }
                validate_policy(&policy)?;
            } else {
                validate_policy(m)?;
            }
            Config::with_root(m, Some(&self.run_path(id)))?;
        }
        Ok(Inventory {
            root: self.inventory.root.clone(),
            digest: hash(&serde_json::to_vec(&services)?),
            services,
            graph,
        })
    }
    /// Same authority and launch restrictions as the explicit native editor.
    pub fn scalar_editable(&self, selector: &str) -> bool {
        matches!(
            selector.split('.').next(),
            Some("enabled" | "autostart" | "monitoring" | "restartPolicy")
        )
    }
    pub fn patch_source(&self, id: &str) -> Result<String> {
        ensure!(
            self.live.is_empty()
                && self.retry.is_empty()
                && self.saved.desired.is_empty()
                && self.saved.owners.is_empty(),
            "not stopped"
        );
        let editor = self.editor.as_ref().context("immutable catalog")?;
        ensure!(
            editor.state.pending.is_none()
                && editor.state.backups.len() < 128
                && editor.state.receipts.len() < 128,
            "editor unavailable"
        );
        let source = self.config_document(id)?;
        Ok(source["hash"].as_str().context("hash")?.to_owned())
    }
    pub fn validate_patch(&self, id: &str, next: &V) -> Result<()> {
        ensure!(self.inventory.services.contains_key(id), "unknown service");
        let bytes = format!("{}\n", serde_json::to_string_pretty(next)?);
        self.edited_inventory(id, document(bytes.as_bytes())?)?;
        Ok(())
    }
    pub fn config_document(&self, id: &str) -> Result<V> {
        ensure!(!self.blocked, "reopen required");
        let editor = self.editor.as_ref().context("immutable catalog")?;
        ensure!(self.inventory.services.contains_key(id), "unknown service");
        self.validate_current()?;
        let bytes = editor.workspace.catalog_read(id)?;
        document(&bytes)?;
        let content = String::from_utf8(bytes)?;
        let revisions: Vec<_> = editor
            .state
            .backups
            .iter()
            .rev()
            .filter(|b| b.service == id)
            .map(Backup::public)
            .collect();
        Ok(
            json!({"serviceId":id,"fileName":"server.json","path":"service.json","content":content,"hash":hash(content.as_bytes()),"updatedAt":editor.state.backups.iter().rev().find(|b|b.service==id).map(|b|b.at.clone()).unwrap_or_else(||"1970-01-01T00:00:00.000Z".into()),"backupCount":revisions.len(),"revisions":revisions,"revision":self.revision,"safety":{"rawSecretValuesLoaded":false,"omittedSensitiveFields":["resolved environment values","provider credentials","authorization headers","runtime-only process state"]}}),
        )
    }
    pub fn restore_candidate(
        &self,
        id: &str,
        revision: &str,
        before: &str,
        current: &str,
    ) -> Result<String> {
        ensure!(
            self.live.is_empty()
                && self.retry.is_empty()
                && self.saved.desired.is_empty()
                && self.saved.owners.is_empty(),
            "not stopped"
        );
        let editor = self.editor.as_ref().context("immutable catalog")?;
        ensure!(
            editor.state.pending.is_none()
                && editor.state.backups.len() < 128
                && editor.state.receipts.len() < 128,
            "editor unavailable"
        );
        let source = self.config_document(id)?;
        ensure!(
            before != current && source["hash"] == current,
            "source changed"
        );
        let mut rows = editor
            .state
            .backups
            .iter()
            .filter(|b| b.service == id && b.id == revision);
        let row = rows.next().context("missing backup")?;
        ensure!(
            rows.next().is_none() && row.before == before && hash(row.content.as_bytes()) == before,
            "backup changed"
        );
        let value = document(row.content.as_bytes())?;
        ensure!(value["id"] == id, "backup service changed");
        self.edited_inventory(id, value)?;
        Ok(row.content.clone())
    }
    pub fn restore_config(&mut self, id: &str, plan: &V, key: &str) -> Result<V> {
        let field = |k: &str| plan[k].as_str().context("invalid restore binding");
        let before = field("backupHash")?;
        let current = field("currentHash")?;
        let content = self.restore_candidate(id, field("revisionId")?, before, current)?;
        let body =
            json!({"content":content,"expectedRevision":self.revision,"expectedHash":current});
        let (status, _) = self.publish_config(id, &body, Some(key), true)?;
        ensure!(
            status == 200 && self.config_document(id)?["hash"] == before,
            "restore not verified"
        );
        Ok(V::Null)
    }
    pub fn save_config_document(
        &mut self,
        id: &str,
        body: &V,
        key: Option<&str>,
    ) -> Result<(u16, V)> {
        self.publish_config(id, body, key, false)
    }
    fn publish_config(
        &mut self,
        id: &str,
        body: &V,
        key: Option<&str>,
        exact_backup: bool,
    ) -> Result<(u16, V)> {
        self.broker_effect_allowed()?;
        ensure!(!self.blocked, "reopen required");
        let bad = |status, error| Ok((status, json!({"error":error})));
        let Some(editor) = self.editor.as_ref() else {
            return bad(409, "immutable_catalog");
        };
        if !self.inventory.services.contains_key(id) {
            return bad(404, "unknown_service");
        };
        let Some(body_object) = body.as_object() else {
            return bad(400, "invalid_body");
        };
        if !body_object.keys().all(|k| {
            matches!(
                k.as_str(),
                "content" | "actor" | "reason" | "expectedHash" | "expectedRevision"
            )
        }) {
            return bad(400, "invalid_body");
        };
        if ["actor", "reason"].iter().any(|k| {
            body_object
                .get(*k)
                .is_some_and(|v| !v.is_string() && !v.is_null())
        }) {
            return bad(400, "invalid_body");
        }
        let Some(key) = key.filter(|k| hex(k)) else {
            return bad(428, "idempotency_required");
        };
        let fingerprint = hash(&serde_json::to_vec(&(id, body))?);
        if let Some(prior) = editor.state.receipts.get(key) {
            return Ok(if prior.fingerprint == fingerprint {
                (prior.status, prior.result.clone())
            } else {
                (409, json!({"error":"idempotency_conflict"}))
            });
        };
        if editor.state.pending.is_some() {
            return bad(409, "publication_recovery_required");
        };
        if body["expectedRevision"].as_u64() != Some(self.revision) {
            return bad(409, "revision_conflict");
        };
        let Some(expected) = body["expectedHash"].as_str().filter(|s| hex(s)) else {
            return bad(428, "hash_required");
        };
        if !self.live.is_empty()
            || !self.retry.is_empty()
            || !self.saved.desired.is_empty()
            || !self.saved.owners.is_empty()
        {
            return bad(409, "runtime_not_stopped");
        };
        self.validate_current()?;
        let previous = editor.workspace.catalog_read(id)?;
        document(&previous)?;
        if hash(&previous) != expected {
            return bad(409, "hash_conflict");
        };
        let Some(content) = body["content"].as_str() else {
            return bad(400, "invalid_body");
        };
        let value = match document(content.as_bytes()) {
            Ok(v) => v,
            Err(_) => return bad(400, "invalid_or_sensitive_document"),
        };
        if value["id"] != id {
            return bad(400, "identity_conflict");
        };
        let next_inventory = match self.edited_inventory(id, value.clone()) {
            Ok(v) => v,
            Err(_) => return bad(400, "unsupported_document"),
        };
        let normalized = if exact_backup {
            content.to_owned()
        } else {
            format!("{}\n", serde_json::to_string_pretty(&value)?)
        };
        if normalized.len() > LIMIT {
            return bad(400, "unsupported_document_size");
        }
        let after = hash(normalized.as_bytes());
        let stamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let backup = Backup {
            id: format!(
                "native-{}-{}",
                editor.workspace.generation()?,
                &expected[..12]
            ),
            service: id.into(),
            before: expected.into(),
            after: after.clone(),
            content: String::from_utf8(previous)?,
            at: stamp.clone(),
        };
        let result = backup.result();
        let mut next = editor.state.clone();
        ensure!(
            next.backups.len() < 128 && next.receipts.len() < 128,
            "editor capacity"
        );
        next.backups.push(backup);
        next.pending = Some(Pending {
            key: key.into(),
            fingerprint: fingerprint.clone(),
            service: id.into(),
            base: self.revision,
            before: expected.into(),
            after,
            old_digest: self.inventory.digest.clone(),
            new_digest: next_inventory.digest.clone(),
            content: normalized.clone(),
            result: result.clone(),
        });
        ensure!(
            serde_json::to_vec(&next)?.len() <= 122880
                && self.operations_fit(&self.operations()?.unwrap_or(json!({})), 8192)?,
            "editor capacity"
        );
        let transaction = (|| -> Result<(u16, V)> {
            self.editor.as_mut().unwrap().save(next)?;
            (self.observer)("catalog_prepared");
            let observer = self.observer;
            self.editor
                .as_ref()
                .unwrap()
                .workspace
                .catalog_publish_observed(id, expected, normalized.as_bytes(), |_| {
                    observer("catalog_staged")
                })?;
            (self.observer)("catalog_published");
            self.inventory = next_inventory;
            self.order = self.inventory.graph.global().map_err(anyhow::Error::msg)?;
            self.saved.digest = self.inventory.digest.clone();
            self.saved.data_paths.remove(id);
            self.persist("catalog_document_updated", None)?;
            (self.observer)("catalog_accepted");
            let editor = self.editor.as_mut().unwrap();
            let mut next = editor.state.clone();
            next.pending = None;
            next.receipts.insert(
                key.into(),
                Receipt {
                    fingerprint,
                    status: 200,
                    result: result.clone(),
                },
            );
            editor.save(next)?;
            (self.observer)("catalog_receipted");
            Ok((200, result))
        })();
        if transaction.is_err() {
            self.blocked = true;
        }
        transaction
    }
}

#[cfg(unix)]
impl Editor {
    pub(super) fn detach_identity(&self, id: &str) -> Result<String> {
        ensure!(self.state.pending.is_none(), "pending editor publication");
        Ok(self.workspace.detachable_identity(id)?)
    }
    pub(super) fn detach(&self, id: &str, identity: &str, key: &str) -> Result<()> {
        self.workspace.detach_registration(id, identity, key)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sensitive_declarations_are_not_editor_documents() {
        for value in [
            json!({"env":{"API_KEY":"fixture-value"}}),
            json!({"env":{"PASS":"fixture-value"}}),
            json!({"endpoint":"https://user:fixture-value@example.invalid"}),
            json!({"config":{"files":[{"content":"password: fixture-value"}]}}),
        ] {
            assert!(document(value.to_string().as_bytes()).is_err());
        }
    }
}
