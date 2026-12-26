use lasso_updater::{Envelope, Trust, Updater, bundle};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

struct Fixture {
    signer: Ed25519KeyPair,
    trust: Trust,
    offer: Value,
}
impl Fixture {
    fn new() -> Self {
        let pkcs = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let signer = Ed25519KeyPair::from_pkcs8(pkcs.as_ref()).unwrap();
        let trust = Trust {
            keys: BTreeMap::from([(
                "fixture".into(),
                signer.public_key().as_ref().try_into().unwrap(),
            )]),
            revoked: BTreeSet::new(),
            channel: "qualification".into(),
        };
        let (target, triple) = bundle::platform().unwrap();
        let mut files = serde_json::Map::new();
        for name in [
            "service-lasso",
            "lasso-gateway",
            "lasso-api",
            "lasso-process-custodian",
        ] {
            files.insert(
                format!("{name}{}", std::env::consts::EXE_SUFFIX),
                json!({"size":64,"sha256":"b".repeat(64),"executable":true}),
            );
        }
        for name in ["core-components.json", "core-provenance.json"] {
            files.insert(
                name.into(),
                json!({"size":64,"sha256":"c".repeat(64),"executable":false}),
            );
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let name = format!("service-lasso-1.0.0-{target}.tar.gz");
        let offer = json!({"schemaVersion":1,"product":"service-lasso-core-bundle","repository":"service-lasso/service-lasso","channel":"qualification","sequence":1,"version":"1.0.0","sourceCommit":"a".repeat(40),"host":lasso_updater::host(),"target":target,"triple":triple,"issued":now-1,"expires":now+600,"archiveName":name,"url":format!("https://github.com/service-lasso/service-lasso/releases/download/1.0.0/{name}"),"size":4096,"sha256":"d".repeat(64),"componentManifestSha256":"c".repeat(64),"files":files});
        Self {
            signer,
            trust,
            offer,
        }
    }
    fn sign_text(&self, payload: String) -> Envelope {
        let signature = self.signer.sign(payload.as_bytes()).as_ref().to_vec();
        Envelope {
            key: "fixture".into(),
            payload,
            signature,
        }
    }
    fn sign(&self, value: &Value) -> Envelope {
        self.sign_text(serde_json::to_string(value).unwrap())
    }
}
#[test]
fn bundle_identity_is_distinct_from_api_image_authority() {
    let f = Fixture::new();
    let envelope = f.sign(&f.offer);
    let verified = bundle::verify_offer(&f.trust, &envelope).unwrap();
    assert_eq!(verified.release().files.len(), 6);
    assert_eq!(verified.envelope().payload, envelope.payload);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("install");
    drop(lasso_state::create_private_workspace(root.clone()).unwrap());
    assert!(
        Updater::open(&root, f.trust.clone())
            .unwrap()
            .inspect(&envelope)
            .is_err()
    );
    let mut api = f.offer.clone();
    api["product"] = json!("service-lasso-core-api");
    assert!(bundle::verify_offer(&f.trust, &f.sign(&api)).is_err());
}
#[test]
fn valid_signatures_do_not_override_closed_bundle_bindings() {
    let f = Fixture::new();
    for (key, value) in [
        ("schemaVersion", json!(2)),
        ("product", json!("service-lasso-core-api")),
        ("repository", json!("foreign/repo")),
        ("channel", json!("stable")),
        ("sequence", json!(0)),
        ("version", json!("../1")),
        ("sourceCommit", json!("A".repeat(40))),
        ("host", json!("foreign")),
        ("target", json!("foreign")),
        ("triple", json!("foreign")),
        ("archiveName", json!("lasso-api")),
        ("url", json!("https://invalid.example/bundle")),
        ("size", json!(0)),
        ("sha256", json!("short")),
        ("componentManifestSha256", json!("d".repeat(64))),
        ("unknown", json!(true)),
        ("issued", json!(u64::MAX)),
        ("expires", json!(0)),
    ] {
        let mut changed = f.offer.clone();
        changed[key] = value;
        assert!(
            bundle::verify_offer(&f.trust, &f.sign(&changed)).is_err(),
            "admitted changed {key}"
        );
    }
    let mut unknown = f.offer.clone();
    unknown["files"]["extra"] = json!({"size":1,"sha256":"a".repeat(64),"executable":false});
    assert!(bundle::verify_offer(&f.trust, &f.sign(&unknown)).is_err());
    for (key, value) in [
        ("size", json!(0)),
        ("size", json!(u64::MAX)),
        ("executable", json!(true)),
        ("sha256", json!("bad")),
        ("extra", json!(0)),
    ] {
        let mut changed = f.offer.clone();
        changed["files"]["core-provenance.json"][key] = value;
        assert!(bundle::verify_offer(&f.trust, &f.sign(&changed)).is_err());
    }
    let raw = serde_json::to_string(&f.offer).unwrap();
    let duplicate = raw.replacen('{', "{\"sequence\":1,", 1);
    assert!(bundle::verify_offer(&f.trust, &f.sign_text(duplicate)).is_err());
}
#[test]
fn release_signature_revocation_and_freshness_are_mandatory() {
    let f = Fixture::new();
    let signed = f.sign(&f.offer);
    let mut changed = signed.clone();
    changed.signature[0] ^= 1;
    assert!(bundle::verify_offer(&f.trust, &changed).is_err());
    let mut trust = f.trust.clone();
    trust.revoked.insert("fixture".into());
    assert!(bundle::verify_offer(&trust, &signed).is_err());
    assert!(bundle::verify_offer(&Fixture::new().trust, &signed).is_err());
    let mut expired = f.offer.clone();
    expired["issued"] = json!(1);
    expired["expires"] = json!(2);
    assert!(bundle::verify_offer(&f.trust, &f.sign(&expired)).is_err());
    let mut future = f.offer.clone();
    let issued = future["expires"].as_u64().unwrap();
    future["issued"] = json!(issued);
    future["expires"] = json!(issued + 600);
    assert!(bundle::verify_offer(&f.trust, &f.sign(&future)).is_err());
}
fn enrollment() -> bundle::Enrollment {
    bundle::Enrollment {
        schema_version: 1,
        product: "service-lasso-core-bundle".into(),
        bundle_enabled: true,
        policy: lasso_updater::Policy::default(),
    }
}
fn api_release(sequence: u64) -> Value {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    json!({"product":"service-lasso-core-api","channel":"qualification","sequence":sequence,"version":sequence.to_string(),"sourceCommit":"a".repeat(40),"repository":"service-lasso/service-lasso","host":lasso_updater::host(),"stateSchema":1,"protocol":1,"issued":now-1,"expires":now+600,"url":format!("https://github.com/service-lasso/service-lasso/releases/download/{sequence}/lasso-api-{}{}",lasso_updater::host(),std::env::consts::EXE_SUFFIX),"size":64,"sha256":"b".repeat(64)})
}
#[test]
fn independent_bundle_sequence_never_adopts_or_resets_api_image_fence() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("install");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    let api_offer = f.sign(&api_release(100));
    let mut api = Updater::open(&root, f.trust.clone()).unwrap();
    api.observe(&api_offer).unwrap();
    drop(api);
    let snapshot = root.join(".service-lasso/native-state/state.json");
    let before = std::fs::read(&snapshot).unwrap();
    let mut disabled = enrollment();
    disabled.bundle_enabled = false;
    assert!(bundle::Store::open_pre_enrolled(&root, f.trust.clone(), disabled).is_err());
    assert_eq!(std::fs::read(&snapshot).unwrap(), before);
    let mut store = bundle::Store::open_pre_enrolled(&root, f.trust.clone(), enrollment()).unwrap();
    assert_eq!(store.highest_sequence().unwrap(), 0);
    assert!(bundle::Store::open_pre_enrolled(&root, f.trust.clone(), enrollment()).is_err());
    let mut second = f.offer.clone();
    second["sequence"] = json!(2);
    let offer = f.sign(&second);
    let inspected = store.inspect(&offer).unwrap();
    assert!(store.permits_activation(&inspected, true).is_err());
    let observed = store.observe(&offer).unwrap();
    assert!(store.permits_activation(&observed, true).unwrap());
    assert!(!store.permits_activation(&observed, false).unwrap());
    assert_eq!(store.highest_sequence().unwrap(), 2);
    let after = std::fs::read(&snapshot).unwrap();
    store.observe(&offer).unwrap();
    assert_eq!(std::fs::read(&snapshot).unwrap(), after);
    assert!(store.observe(&f.sign(&f.offer)).is_err());
    let mut conflicting = second.clone();
    conflicting["sha256"] = json!("e".repeat(64));
    assert!(store.observe(&f.sign(&conflicting)).is_err());
    assert_eq!(std::fs::read(&snapshot).unwrap(), after);
    drop(store);
    let mut reopened =
        bundle::Store::open_pre_enrolled(&root, f.trust.clone(), enrollment()).unwrap();
    assert_eq!(reopened.highest_sequence().unwrap(), 2);
    assert!(reopened.observe(&f.sign(&f.offer)).is_err());
    drop(reopened);
    let mut paused = enrollment();
    paused.policy.paused = true;
    let paused_store = bundle::Store::open_pre_enrolled(&root, f.trust.clone(), paused).unwrap();
    let retained = paused_store.inspect(&offer).unwrap();
    assert!(!paused_store.permits_activation(&retained, true).unwrap());
    assert_eq!(paused_store.highest_sequence().unwrap(), 2);
    assert_eq!(std::fs::read(&snapshot).unwrap(), after);
    drop(paused_store);
    let api = Updater::open(&root, f.trust.clone()).unwrap();
    assert!(api.inspect(&api_offer).is_ok());
    assert!(api.inspect(&f.sign(&api_release(99))).is_err());
    drop(api);
    assert!(bundle::Store::open_pre_enrolled(&root, Fixture::new().trust, enrollment()).is_err());
    let mut revoked = f.trust.clone();
    revoked.revoked.insert("fixture".into());
    assert!(bundle::Store::open_pre_enrolled(&root, revoked, enrollment()).is_err());
    assert_eq!(std::fs::read(&snapshot).unwrap(), after);
}
#[test]
fn inconsistent_bundle_sequence_evidence_refuses_reopen() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("install");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    let mut store = bundle::Store::open_pre_enrolled(&root, f.trust.clone(), enrollment()).unwrap();
    store.observe(&f.sign(&f.offer)).unwrap();
    drop(store);
    let mut state = lasso_state::Workspace::open(&root).unwrap();
    let mut record = state.read("core-bundle-install-v1").unwrap().unwrap();
    record["highest"] = json!(3);
    let revision = state.generation().unwrap();
    state
        .commit(
            revision,
            vec![lasso_state::Change::put("core-bundle-install-v1", record)],
        )
        .unwrap();
    drop(state);
    assert!(bundle::Store::open_pre_enrolled(&root, f.trust.clone(), enrollment()).is_err());
    let missing = dir.path().join("foreign");
    assert!(bundle::Store::open_pre_enrolled(&missing, f.trust, enrollment()).is_err());
    assert!(!missing.exists());
}
#[test]
fn missing_sequence_never_resets_a_previously_used_bundle_installation() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("install");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    let fresh = bundle::Store::open_pre_enrolled(&root, f.trust.clone(), enrollment()).unwrap();
    assert_eq!(fresh.highest_sequence().unwrap(), 0);
    drop(fresh);
    let mut used = bundle::Store::open_pre_enrolled(&root, f.trust.clone(), enrollment()).unwrap();
    used.observe(&f.sign(&f.offer)).unwrap();
    drop(used);
    let mut owner = lasso_state::Workspace::open(&root).unwrap();
    let revision = owner.generation().unwrap();
    owner
        .commit(
            revision,
            vec![lasso_state::Change::delete("core-bundle-install-v1")],
        )
        .unwrap();
    drop(owner);
    let snapshot = root.join(".service-lasso/native-state/state.json");
    let before = std::fs::read(&snapshot).unwrap();
    assert!(bundle::Store::open_pre_enrolled(&root, f.trust.clone(), enrollment()).is_err());
    assert_eq!(std::fs::read(&snapshot).unwrap(), before);
    let selected = dir.path().join("selected");
    let mut owner = lasso_state::create_private_workspace(&selected).unwrap();
    let revision = owner.generation().unwrap();
    owner
        .commit(
            revision,
            vec![lasso_state::Change::put(
                "core-bundle-selection-v1",
                json!({"unknown":true}),
            )],
        )
        .unwrap();
    drop(owner);
    assert!(bundle::Store::open_pre_enrolled(&selected, f.trust.clone(), enrollment()).is_err());
    let installed = dir.path().join("installed");
    drop(lasso_state::create_private_workspace(&installed).unwrap());
    let file = installed.join(".bundle-foreign");
    std::fs::write(&file, b"foreign installation evidence").unwrap();
    assert!(bundle::Store::open_pre_enrolled(&installed, f.trust, enrollment()).is_err());
    assert_eq!(
        std::fs::read(file).unwrap(),
        b"foreign installation evidence"
    );
}

#[test]
fn mixed_case_reserved_bundle_names_are_prior_custody_evidence() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    for (index, name) in [".BUNDLE-FOREIGN", "Native-Bundles", "BUNDLES"]
        .iter()
        .enumerate()
    {
        let root = dir.path().join(format!("store-{index}"));
        drop(lasso_state::create_private_workspace(&root).unwrap());
        let foreign = root.join(name);
        std::fs::create_dir(&foreign).unwrap();
        assert!(bundle::Store::open_pre_enrolled(&root, f.trust.clone(), enrollment()).is_err());
        assert!(foreign.is_dir());
        let workspace = lasso_state::Workspace::open(&root).unwrap();
        assert_eq!(workspace.generation().unwrap(), 0);
    }
}

#[test]
fn qualified_version_spelling_matches_product_packaging() {
    let fixture = Fixture::new();
    for (version, accepted) in [
        ("1".to_owned(), true),
        ("1.0.0+fixture".to_owned(), true),
        (format!("1{}", "x".repeat(95)), true),
        (format!("1{}", "x".repeat(96)), false),
        ("1_bad".to_owned(), false),
        ("next".to_owned(), false),
    ] {
        let mut value = fixture.offer.clone();
        value["version"] = json!(version);
        let name = format!(
            "service-lasso-{version}-{}.tar.gz",
            value["target"].as_str().unwrap()
        );
        value["archiveName"] = json!(name);
        value["url"] = json!(format!(
            "https://github.com/service-lasso/service-lasso/releases/download/{version}/{name}"
        ));
        assert_eq!(
            bundle::verify_offer(&fixture.trust, &fixture.sign(&value)).is_ok(),
            accepted
        );
    }
}
