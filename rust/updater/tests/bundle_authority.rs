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
