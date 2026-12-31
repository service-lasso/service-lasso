use lasso_catalog::trust::{
    ApprovalMethod, BUILT_IN_PUBLISHER_ID, BUILT_IN_PUBLISHER_KEY_ID,
    BUILT_IN_PUBLISHER_PUBLIC_KEY, InsecurePolicyRecord, KeyRotationStatement, PublisherScope,
    PublisherStatus, PublisherTrustStore, ReleaseManifest, SignedReleaseManifest,
    TrustedInstallReceipt, insecure_policy_reference, publisher_reference,
    validate_insecure_policy_reference, validate_publisher_reference,
};
use lasso_catalog::{Host, Installer, Receipt, Selection};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const MASTER: [u8; 32] = [0x5a; 32];
const NOW: u64 = 1_700_000_000;
const EXPIRES: u64 = 1_800_000_000;

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn pubkey_bytes(keypair: &Ed25519KeyPair) -> [u8; 32] {
    keypair.public_key().as_ref().try_into().unwrap()
}

fn keypair() -> (Ed25519KeyPair, [u8; 32]) {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let public = pubkey_bytes(&keypair);
    (keypair, public)
}

fn scope(repo_owner: &str, service_id: &str) -> PublisherScope {
    PublisherScope {
        repositories: vec![format!("{repo_owner}/*")],
        service_ids: vec![service_id.to_owned()],
    }
}

fn selection(service_id: &str, repo: &str, tag: &str, sha256: &str) -> Selection {
    Selection {
        service_id: service_id.into(),
        version: tag.trim_start_matches('v').into(),
        host: Host::current(),
        platform_key: "default".into(),
        repo: repo.into(),
        tag: tag.into(),
        asset_name: "service.zip".into(),
        archive_type: "zip".into(),
        asset_url: None,
        sha256: Some(sha256.into()),
        checksum_asset: None,
        command: "bin/tool".into(),
        args: vec![],
    }
}

fn manifest(selection: &Selection, sequence: u64) -> ReleaseManifest {
    ReleaseManifest {
        service_id: selection.service_id.clone(),
        version: selection.version.clone(),
        repository: selection.repo.clone(),
        asset: selection.asset_name.clone(),
        sha256: selection.sha256.clone().unwrap(),
        sequence,
        elf_binaries: BTreeMap::new(),
    }
}

fn approve(
    store: &mut PublisherTrustStore,
    publisher_id: &str,
    key_id: &str,
    public_key: [u8; 32],
    scope: PublisherScope,
) {
    store
        .approve_by_fingerprint(
            publisher_id,
            publisher_id,
            key_id,
            &public_key,
            &sha(&public_key),
            scope,
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
}

fn prefill(root: &Path, selection: &Selection) -> (Installer, PathBuf) {
    let installer = Installer::new(root).unwrap();
    let id = sha(&serde_json::to_vec(selection).unwrap());
    let active = fs::canonicalize(root).unwrap().join(&id);
    fs::create_dir_all(active.join("payload/bin")).unwrap();
    let command = active.join("payload/bin/tool");
    fs::write(&command, b"#!/bin/sh\necho fixture\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&command, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let files = BTreeMap::from([("bin/tool".into(), sha(&fs::read(&command).unwrap()))]);
    let receipt = Receipt {
        selection: selection.clone(),
        sha256: selection.sha256.clone().unwrap(),
        size: 13,
        root: active.join("payload"),
        command,
        args: selection.args.clone(),
        reused: false,
        files,
    };
    fs::write(
        active.join("receipt.json"),
        serde_json::to_vec_pretty(&receipt).unwrap(),
    )
    .unwrap();
    (installer, active)
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = *chunk.get(1).unwrap_or(&0);
        let c = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(a >> 2) as usize] as char);
        out.push(TABLE[(((a & 0x03) << 4) | (b >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b & 0x0f) << 2) | (c >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(c & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn pem_public_key(public_key: &[u8; 32]) -> String {
    let mut der = vec![
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    ];
    der.extend_from_slice(public_key);
    format!(
        "-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----\n",
        base64_encode(&der)
    )
}

fn signed(
    selection: &Selection,
    sequence: u64,
    publisher_id: &str,
    key_id: &str,
    keypair: &Ed25519KeyPair,
) -> SignedReleaseManifest {
    SignedReleaseManifest::sign(manifest(selection, sequence), publisher_id, key_id, keypair)
        .unwrap()
}

fn events(store: &PublisherTrustStore, action: &str) -> usize {
    store
        .audit_events()
        .iter()
        .filter(|event| event.action == action)
        .count()
}

#[test]
fn official_builtin_publisher_install_succeeds_and_writes_verified_hmac_receipt() {
    let default_store = PublisherTrustStore::in_memory(MASTER);
    let built_in = default_store
        .get_publisher(BUILT_IN_PUBLISHER_ID, BUILT_IN_PUBLISHER_KEY_ID)
        .unwrap()
        .unwrap();
    assert_eq!(built_in.public_key, BUILT_IN_PUBLISHER_PUBLIC_KEY);
    assert_eq!(built_in.approval.approval_method, ApprovalMethod::BuiltIn);
    assert_eq!(built_in.scope.repositories, vec!["service-lasso/*"]);
    assert!(built_in.matches_scope("service-lasso/example", "example"));

    let (signer, public) = keypair();
    let mut store =
        PublisherTrustStore::in_memory_with_builtin(MASTER, "official-fixture-v1", public);
    let sha = sha(b"official archive");
    let selection = selection("example", "service-lasso/example", "v1", &sha);
    let signed = signed(
        &selection,
        1,
        BUILT_IN_PUBLISHER_ID,
        "official-fixture-v1",
        &signer,
    );
    let cache = tempfile::tempdir().unwrap();
    let (installer, active) = prefill(cache.path(), &selection);
    let receipt = installer
        .acquire_trusted(&selection, Some(&signed), &mut store, NOW, true, true)
        .unwrap();
    assert_eq!(receipt.publisher_id.as_deref(), Some("service-lasso"));
    assert_eq!(receipt.key_id.as_deref(), Some("official-fixture-v1"));
    assert!(!receipt.insecure_execution);
    assert!(active.join("trusted-receipt.json").is_file());
    store.verify_install_receipt(&receipt).unwrap();
}

#[test]
fn third_party_fingerprint_approval_install_succeeds() {
    let (signer, public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    let record = store
        .approve_by_fingerprint(
            "acme",
            "Acme",
            "acme-1",
            &public,
            &sha(&public),
            scope("acme", "widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
    assert_eq!(
        record.approval.approval_method,
        ApprovalMethod::FingerprintConfirmed
    );
    let sha = sha(b"acme archive");
    let selection = selection("widget", "acme/widget", "v1", &sha);
    let signed = signed(&selection, 1, "acme", "acme-1", &signer);
    let cache = tempfile::tempdir().unwrap();
    let (installer, _) = prefill(cache.path(), &selection);
    let receipt = installer
        .acquire_trusted(&selection, Some(&signed), &mut store, NOW, true, true)
        .unwrap();
    assert_eq!(receipt.publisher_id.as_deref(), Some("acme"));
    assert_eq!(receipt.key_id.as_deref(), Some("acme-1"));
    assert_eq!(events(&store, "trust.install.verified"), 1);
}

#[test]
fn third_party_pem_import_install_succeeds() {
    let (signer, public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    let record = store
        .import_publisher_key(
            "acme",
            "Acme",
            "pem-1",
            &pem_public_key(&public),
            scope("acme", "widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
    assert_eq!(
        record.approval.approval_method,
        ApprovalMethod::ImportedCert
    );
    assert_eq!(record.public_key, public);
    let sha = sha(b"pem archive");
    let selection = selection("widget", "acme/widget", "v1", &sha);
    let signed = signed(&selection, 1, "acme", "pem-1", &signer);
    let cache = tempfile::tempdir().unwrap();
    let (installer, _) = prefill(cache.path(), &selection);
    let receipt = installer
        .acquire_trusted(&selection, Some(&signed), &mut store, NOW, true, true)
        .unwrap();
    assert_eq!(receipt.key_id.as_deref(), Some("pem-1"));

    // Raw 32-byte hexadecimal import is also accepted.
    let (_, hex_public) = keypair();
    let imported = store
        .import_publisher_key(
            "hexco",
            "Hex Co",
            "hex-1",
            &"0".repeat(64),
            scope("hexco", "widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap_err();
    assert!(imported.to_string().contains("public key"));
    let hex = hex_public
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let record = store
        .import_publisher_key(
            "hexco",
            "Hex Co",
            "hex-1",
            &hex,
            scope("hexco", "widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
    assert_eq!(record.public_key, hex_public);
}

#[test]
fn same_publisher_update_with_equal_or_higher_sequence_succeeds() {
    let (signer, public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    approve(
        &mut store,
        "acme",
        "acme-1",
        public,
        scope("acme", "widget"),
    );
    let cache = tempfile::tempdir().unwrap();
    let sha1 = sha(b"v1");
    let first = selection("widget", "acme/widget", "v1", &sha1);
    let (installer, _) = prefill(cache.path(), &first);
    let manifest1 = signed(&first, 5, "acme", "acme-1", &signer);
    let current = installer
        .acquire_trusted(&first, Some(&manifest1), &mut store, NOW, true, true)
        .unwrap();
    assert_eq!(current.sequence, 5);

    let sha2 = sha(b"v2");
    let second = selection("widget", "acme/widget", "v2", &sha2);
    let (installer2, _) = prefill(cache.path(), &second);
    let manifest2 = signed(&second, 5, "acme", "acme-1", &signer);
    let updated = installer2
        .update_trusted(
            &current,
            &second,
            Some(&manifest2),
            None,
            &mut store,
            NOW + 1,
            true,
            true,
        )
        .unwrap();
    assert_eq!(updated.sequence, 5);
    assert_eq!(updated.version, "2");

    let sha3 = sha(b"v3");
    let third = selection("widget", "acme/widget", "v3", &sha3);
    let (installer3, _) = prefill(cache.path(), &third);
    let manifest3 = signed(&third, 6, "acme", "acme-1", &signer);
    let updated = installer3
        .update_trusted(
            &updated,
            &third,
            Some(&manifest3),
            None,
            &mut store,
            NOW + 2,
            true,
            true,
        )
        .unwrap();
    assert_eq!(updated.sequence, 6);
    assert_eq!(updated.key_id.as_deref(), Some("acme-1"));
}

#[test]
fn old_key_signed_rotation_update_succeeds_and_advances_key_id() {
    let (old_signer, old_public) = keypair();
    let (new_signer, new_public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    let shared_scope = scope("acme", "widget");
    approve(
        &mut store,
        "acme",
        "acme-1",
        old_public,
        shared_scope.clone(),
    );
    let cache = tempfile::tempdir().unwrap();
    let sha1 = sha(b"rotation v1");
    let first = selection("widget", "acme/widget", "v1", &sha1);
    let (installer, _) = prefill(cache.path(), &first);
    let manifest1 = signed(&first, 1, "acme", "acme-1", &old_signer);
    let current = installer
        .acquire_trusted(&first, Some(&manifest1), &mut store, NOW, true, true)
        .unwrap();
    let mut statement = KeyRotationStatement {
        publisher_id: "acme".into(),
        old_key_id: "acme-1".into(),
        new_key_id: "acme-2".into(),
        new_public_key: new_public,
        scope: shared_scope,
        valid_from: 0,
        expires_at: EXPIRES,
        sequence: 2,
        issued_at: NOW,
        signature: vec![],
    };
    statement.sign(&old_signer).unwrap();
    let rotated = store
        .rotate_publisher_key(&statement, false, "", NOW)
        .unwrap();
    assert_eq!(rotated.rotated_from_key_id.as_deref(), Some("acme-1"));
    assert_eq!(rotated.key_id, "acme-2");

    let sha2 = sha(b"rotation v2");
    let second = selection("widget", "acme/widget", "v2", &sha2);
    let (installer2, _) = prefill(cache.path(), &second);
    let manifest2 = signed(&second, 2, "acme", "acme-2", &new_signer);
    let updated = installer2
        .update_trusted(
            &current,
            &second,
            Some(&manifest2),
            Some(&statement),
            &mut store,
            NOW + 1,
            true,
            true,
        )
        .unwrap();
    assert_eq!(updated.key_id.as_deref(), Some("acme-2"));
    assert_eq!(updated.publisher_id.as_deref(), Some("acme"));
    assert_eq!(updated.sequence, 2);
}

#[test]
fn operator_approved_rotation_update_succeeds() {
    let (old_signer, old_public) = keypair();
    let (new_signer, new_public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    let shared_scope = scope("acme", "widget");
    approve(
        &mut store,
        "acme",
        "acme-1",
        old_public,
        shared_scope.clone(),
    );
    let cache = tempfile::tempdir().unwrap();
    let sha1 = sha(b"operator rotation v1");
    let first = selection("widget", "acme/widget", "v1", &sha1);
    let (installer, _) = prefill(cache.path(), &first);
    let manifest1 = signed(&first, 1, "acme", "acme-1", &old_signer);
    let current = installer
        .acquire_trusted(&first, Some(&manifest1), &mut store, NOW, true, true)
        .unwrap();
    let statement = KeyRotationStatement {
        publisher_id: "acme".into(),
        old_key_id: "acme-1".into(),
        new_key_id: "acme-2".into(),
        new_public_key: new_public,
        scope: shared_scope,
        valid_from: 0,
        expires_at: EXPIRES,
        sequence: 2,
        issued_at: NOW,
        signature: vec![],
    };
    let rotated = store
        .rotate_publisher_key(&statement, true, "operator", NOW)
        .unwrap();
    assert_eq!(rotated.rotated_from_key_id.as_deref(), Some("acme-1"));

    let sha2 = sha(b"operator rotation v2");
    let second = selection("widget", "acme/widget", "v2", &sha2);
    let (installer2, _) = prefill(cache.path(), &second);
    let manifest2 = signed(&second, 2, "acme", "acme-2", &new_signer);
    let updated = installer2
        .update_trusted(
            &current,
            &second,
            Some(&manifest2),
            Some(&statement),
            &mut store,
            NOW + 1,
            true,
            true,
        )
        .unwrap();
    assert_eq!(updated.key_id.as_deref(), Some("acme-2"));
}

#[test]
fn per_service_insecure_execution_allows_unsigned_install_and_launch_with_warning_and_audit() {
    let mut store = PublisherTrustStore::in_memory(MASTER);
    let policy = store
        .set_insecure_policy("widget", true, false, "operator", "fixture", NOW)
        .unwrap();
    assert!(policy.allow_insecure_execution);
    let warning = store.insecure_warning_status("widget").unwrap().unwrap();
    assert!(warning.warning);
    assert!(warning.allow_insecure_execution);
    let sha = sha(b"unsigned archive");
    let selection = selection("widget", "acme/widget", "v1", &sha);
    let cache = tempfile::tempdir().unwrap();
    let (installer, _) = prefill(cache.path(), &selection);
    let receipt = installer
        .acquire_trusted(&selection, None, &mut store, NOW, true, true)
        .unwrap();
    assert!(receipt.insecure_execution);
    assert!(receipt.publisher_id.is_none());
    let decision =
        Installer::verify_launch_trusted(cache.path(), &selection, &receipt, &mut store, NOW + 1)
            .unwrap();
    assert!(decision.allowed);
    assert!(decision.insecure);
    assert!(events(&store, "service.insecure.policy.enabled") >= 1);
    assert_eq!(events(&store, "trust.install.insecure"), 1);
    assert_eq!(events(&store, "trust.launch.insecure"), 1);
}

#[test]
fn per_service_insecure_updates_allows_unsigned_update_and_emits_audit() {
    let (signer, public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    approve(
        &mut store,
        "acme",
        "acme-1",
        public,
        scope("acme", "widget"),
    );
    let cache = tempfile::tempdir().unwrap();
    let sha1 = sha(b"insecure update v1");
    let first = selection("widget", "acme/widget", "v1", &sha1);
    let (installer, _) = prefill(cache.path(), &first);
    let manifest1 = signed(&first, 1, "acme", "acme-1", &signer);
    let current = installer
        .acquire_trusted(&first, Some(&manifest1), &mut store, NOW, true, true)
        .unwrap();
    store
        .set_insecure_policy(
            "widget",
            false,
            true,
            "operator",
            "allow unsigned update",
            NOW,
        )
        .unwrap();
    let sha2 = sha(b"insecure update v2");
    let second = selection("widget", "acme/widget", "v2", &sha2);
    let (installer2, _) = prefill(cache.path(), &second);
    let updated = installer2
        .update_trusted(
            &current,
            &second,
            None,
            None,
            &mut store,
            NOW + 1,
            true,
            true,
        )
        .unwrap();
    assert!(updated.insecure_execution);
    assert_eq!(updated.sequence, current.sequence);
    assert_eq!(events(&store, "trust.update.insecure"), 1);
}

#[test]
fn turning_insecure_flags_off_restores_deny_by_default() {
    let mut store = PublisherTrustStore::in_memory(MASTER);
    store
        .set_insecure_policy("widget", true, true, "operator", "temporary", NOW)
        .unwrap();
    let sha1 = sha(b"temporary v1");
    let first = selection("widget", "acme/widget", "v1", &sha1);
    let cache = tempfile::tempdir().unwrap();
    let (installer, _) = prefill(cache.path(), &first);
    let receipt = installer
        .acquire_trusted(&first, None, &mut store, NOW, true, true)
        .unwrap();
    Installer::verify_launch_trusted(cache.path(), &first, &receipt, &mut store, NOW + 1).unwrap();
    store
        .set_insecure_policy("widget", false, false, "operator", "restore", NOW + 2)
        .unwrap();
    assert!(
        Installer::verify_launch_trusted(cache.path(), &first, &receipt, &mut store, NOW + 3)
            .is_err()
    );
    let sha2 = sha(b"temporary v2");
    let second = selection("widget", "acme/widget", "v2", &sha2);
    let (installer2, _) = prefill(cache.path(), &second);
    assert!(
        installer2
            .update_trusted(
                &receipt,
                &second,
                None,
                None,
                &mut store,
                NOW + 3,
                true,
                true,
            )
            .is_err()
    );
    assert_eq!(events(&store, "service.insecure.policy.disabled"), 1);
}

#[test]
fn unsigned_install_is_rejected_by_default_without_populating_cache() {
    let mut store = PublisherTrustStore::in_memory(MASTER);
    let sha = sha(b"unsigned archive");
    let selection = selection("widget", "acme/widget", "v1", &sha);
    let cache = tempfile::tempdir().unwrap();
    let installer = Installer::new(cache.path()).unwrap();
    let error = installer
        .acquire_trusted(&selection, None, &mut store, NOW, true, true)
        .unwrap_err();
    assert!(error.to_string().contains("unsigned"));
    assert_eq!(fs::read_dir(cache.path()).unwrap().count(), 0);
    assert_eq!(events(&store, "trust.install.denied"), 1);
}

#[test]
fn unknown_publisher_and_bad_signatures_are_rejected() {
    let (signer, public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    let sha = sha(b"unknown publisher");
    let selection = selection("widget", "acme/widget", "v1", &sha);
    let cache = tempfile::tempdir().unwrap();
    let installer = Installer::new(cache.path()).unwrap();
    let unknown = signed(&selection, 1, "unknown", "key-1", &signer);
    assert!(
        installer
            .acquire_trusted(&selection, Some(&unknown), &mut store, NOW, true, true)
            .is_err()
    );

    approve(
        &mut store,
        "acme",
        "acme-1",
        public,
        scope("acme", "widget"),
    );
    let mut tampered = signed(&selection, 1, "acme", "acme-1", &signer);
    tampered.manifest.sequence = 2;
    assert!(
        installer
            .acquire_trusted(&selection, Some(&tampered), &mut store, NOW, true, true,)
            .is_err()
    );
    let mut bad_signature = signed(&selection, 1, "acme", "acme-1", &signer);
    bad_signature.signature[0] ^= 0xff;
    assert!(
        installer
            .acquire_trusted(
                &selection,
                Some(&bad_signature),
                &mut store,
                NOW,
                true,
                true,
            )
            .is_err()
    );
    assert_eq!(fs::read_dir(cache.path()).unwrap().count(), 0);
}

#[test]
fn repository_or_service_outside_scope_is_rejected() {
    let (signer, public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    approve(
        &mut store,
        "acme",
        "acme-1",
        public,
        scope("acme", "widget"),
    );
    let cache = tempfile::tempdir().unwrap();
    let installer = Installer::new(cache.path()).unwrap();

    let digest = sha(b"wrong repo");
    let wrong_repo = selection("widget", "other/widget", "v1", &digest);
    let manifest = signed(&wrong_repo, 1, "acme", "acme-1", &signer);
    assert!(
        installer
            .acquire_trusted(&wrong_repo, Some(&manifest), &mut store, NOW, true, true,)
            .is_err()
    );

    let digest = sha(b"wrong service");
    let wrong_service = selection("other", "acme/widget", "v1", &digest);
    let manifest = signed(&wrong_service, 1, "acme", "acme-1", &signer);
    assert!(
        installer
            .acquire_trusted(&wrong_service, Some(&manifest), &mut store, NOW, true, true,)
            .is_err()
    );
}

#[test]
fn publisher_swap_is_rejected_even_for_another_approved_publisher() {
    let (signer_a, public_a) = keypair();
    let (signer_b, public_b) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    approve(
        &mut store,
        "acme",
        "acme-1",
        public_a,
        scope("acme", "widget"),
    );
    approve(
        &mut store,
        "beta",
        "beta-1",
        public_b,
        scope("acme", "widget"),
    );
    let cache = tempfile::tempdir().unwrap();
    let sha1 = sha(b"swap v1");
    let first = selection("widget", "acme/widget", "v1", &sha1);
    let (installer, _) = prefill(cache.path(), &first);
    let manifest1 = signed(&first, 1, "acme", "acme-1", &signer_a);
    let current = installer
        .acquire_trusted(&first, Some(&manifest1), &mut store, NOW, true, true)
        .unwrap();
    let sha2 = sha(b"swap v2");
    let second = selection("widget", "acme/widget", "v2", &sha2);
    let (installer2, _) = prefill(cache.path(), &second);
    let manifest2 = signed(&second, 2, "beta", "beta-1", &signer_b);
    let error = installer2
        .update_trusted(
            &current,
            &second,
            Some(&manifest2),
            None,
            &mut store,
            NOW + 1,
            true,
            true,
        )
        .unwrap_err();
    assert!(error.to_string().contains("publisher swap"));
}

#[test]
fn sequence_downgrade_is_rejected_on_update() {
    let (signer, public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    approve(
        &mut store,
        "acme",
        "acme-1",
        public,
        scope("acme", "widget"),
    );
    let cache = tempfile::tempdir().unwrap();
    let sha1 = sha(b"seq v1");
    let first = selection("widget", "acme/widget", "v1", &sha1);
    let (installer, _) = prefill(cache.path(), &first);
    let manifest1 = signed(&first, 5, "acme", "acme-1", &signer);
    let current = installer
        .acquire_trusted(&first, Some(&manifest1), &mut store, NOW, true, true)
        .unwrap();
    let sha2 = sha(b"seq v2");
    let second = selection("widget", "acme/widget", "v2", &sha2);
    let (installer2, _) = prefill(cache.path(), &second);
    let manifest2 = signed(&second, 4, "acme", "acme-1", &signer);
    let error = installer2
        .update_trusted(
            &current,
            &second,
            Some(&manifest2),
            None,
            &mut store,
            NOW + 1,
            true,
            true,
        )
        .unwrap_err();
    assert!(error.to_string().contains("downgrade"));
}

#[test]
fn expired_publisher_is_rejected_on_install_update_and_launch() {
    let (signer, public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    store
        .approve_by_fingerprint(
            "acme",
            "Acme",
            "short",
            &public,
            &sha(&public),
            scope("acme", "widget"),
            0,
            NOW - 1,
            "operator",
            NOW - 100,
        )
        .unwrap();
    let digest = sha(b"expired archive");
    let expired_selection = selection("widget", "acme/widget", "v1", &digest);
    let cache = tempfile::tempdir().unwrap();
    let (installer, _) = prefill(cache.path(), &expired_selection);
    let manifest = signed(&expired_selection, 1, "acme", "short", &signer);
    assert!(
        installer
            .acquire_trusted(
                &expired_selection,
                Some(&manifest),
                &mut store,
                NOW,
                true,
                true
            )
            .is_err()
    );

    let mut store = PublisherTrustStore::in_memory(MASTER);
    store
        .approve_by_fingerprint(
            "acme",
            "Acme",
            "mid",
            &public,
            &sha(&public),
            scope("acme", "widget"),
            0,
            NOW + 10,
            "operator",
            NOW,
        )
        .unwrap();
    let sha1 = sha(b"mid v1");
    let first = selection("widget", "acme/widget", "v1", &sha1);
    let (installer, _) = prefill(cache.path(), &first);
    let manifest1 = signed(&first, 1, "acme", "mid", &signer);
    let current = installer
        .acquire_trusted(&first, Some(&manifest1), &mut store, NOW, true, true)
        .unwrap();
    let sha2 = sha(b"mid v2");
    let second = selection("widget", "acme/widget", "v2", &sha2);
    let (installer2, _) = prefill(cache.path(), &second);
    let manifest2 = signed(&second, 2, "acme", "mid", &signer);
    assert!(
        installer2
            .update_trusted(
                &current,
                &second,
                Some(&manifest2),
                None,
                &mut store,
                NOW + 20,
                true,
                true,
            )
            .is_err()
    );
    assert!(
        Installer::verify_launch_trusted(cache.path(), &first, &current, &mut store, NOW + 20,)
            .is_err()
    );
}

#[test]
fn disabled_publisher_is_rejected_on_install_update_and_launch() {
    let (signer, public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    approve(
        &mut store,
        "acme",
        "acme-1",
        public,
        scope("acme", "widget"),
    );
    let cache = tempfile::tempdir().unwrap();
    let sha1 = sha(b"disabled v1");
    let first = selection("widget", "acme/widget", "v1", &sha1);
    let (installer, _) = prefill(cache.path(), &first);
    let manifest1 = signed(&first, 1, "acme", "acme-1", &signer);
    let current = installer
        .acquire_trusted(&first, Some(&manifest1), &mut store, NOW, true, true)
        .unwrap();
    store
        .set_publisher_status(
            "acme",
            "acme-1",
            PublisherStatus::Disabled,
            "operator",
            NOW + 1,
        )
        .unwrap();

    assert!(
        Installer::verify_launch_trusted(cache.path(), &first, &current, &mut store, NOW + 2)
            .is_err()
    );
    let sha2 = sha(b"disabled v2");
    let second = selection("widget", "acme/widget", "v2", &sha2);
    let (installer2, _) = prefill(cache.path(), &second);
    let manifest2 = signed(&second, 2, "acme", "acme-1", &signer);
    assert!(
        installer2
            .update_trusted(
                &current,
                &second,
                Some(&manifest2),
                None,
                &mut store,
                NOW + 2,
                true,
                true,
            )
            .is_err()
    );
    let sha3 = sha(b"disabled install");
    let fresh = selection("widget", "acme/widget", "v3", &sha3);
    let (installer3, _) = prefill(cache.path(), &fresh);
    let manifest3 = signed(&fresh, 3, "acme", "acme-1", &signer);
    assert!(
        installer3
            .acquire_trusted(&fresh, Some(&manifest3), &mut store, NOW + 2, true, true)
            .is_err()
    );
}

#[test]
fn revoked_publisher_is_rejected_and_blocks_existing_service_launch() {
    let (signer, public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    approve(
        &mut store,
        "acme",
        "acme-1",
        public,
        scope("acme", "widget"),
    );
    let cache = tempfile::tempdir().unwrap();
    let sha1 = sha(b"revoked v1");
    let first = selection("widget", "acme/widget", "v1", &sha1);
    let (installer, _) = prefill(cache.path(), &first);
    let manifest1 = signed(&first, 1, "acme", "acme-1", &signer);
    let current = installer
        .acquire_trusted(&first, Some(&manifest1), &mut store, NOW, true, true)
        .unwrap();
    store
        .set_publisher_status(
            "acme",
            "acme-1",
            PublisherStatus::Revoked,
            "operator",
            NOW + 1,
        )
        .unwrap();
    assert!(
        Installer::verify_launch_trusted(cache.path(), &first, &current, &mut store, NOW + 2)
            .is_err()
    );
    let sha2 = sha(b"revoked v2");
    let second = selection("widget", "acme/widget", "v2", &sha2);
    let (installer2, _) = prefill(cache.path(), &second);
    let manifest2 = signed(&second, 2, "acme", "acme-1", &signer);
    assert!(
        installer2
            .update_trusted(
                &current,
                &second,
                Some(&manifest2),
                None,
                &mut store,
                NOW + 2,
                true,
                true,
            )
            .is_err()
    );
    let sha3 = sha(b"revoked install");
    let fresh = selection("widget", "acme/widget", "v3", &sha3);
    let (installer3, _) = prefill(cache.path(), &fresh);
    let manifest3 = signed(&fresh, 3, "acme", "acme-1", &signer);
    assert!(
        installer3
            .acquire_trusted(&fresh, Some(&manifest3), &mut store, NOW + 2, true, true)
            .is_err()
    );
}

#[test]
fn tampered_swapped_and_rolled_back_trust_records_are_rejected() {
    let (_signer, public) = keypair();
    let (_, other_public) = keypair();
    let trust_dir = tempfile::tempdir().unwrap();
    let mut store = PublisherTrustStore::open(trust_dir.path(), MASTER).unwrap();
    approve(
        &mut store,
        "acme",
        "acme-1",
        public,
        scope("acme", "widget"),
    );
    let path = trust_dir.path().join("trust/publishers/acme/acme-1.json");
    let original = fs::read(&path).unwrap();
    let mut value: Value = serde_json::from_slice(&original).unwrap();
    value["record"]["displayName"] = Value::String("tampered".into());
    fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    assert!(store.get_publisher("acme", "acme-1").is_err());

    // Restore valid record, then swap in another publisher's validly signed record.
    approve(
        &mut store,
        "beta",
        "beta-1",
        other_public,
        scope("acme", "widget"),
    );
    fs::write(&path, &original).unwrap();
    let beta_path = trust_dir.path().join("trust/publishers/beta/beta-1.json");
    let beta_bytes = fs::read(&beta_path).unwrap();
    fs::write(&path, &beta_bytes).unwrap();
    assert!(store.get_publisher("acme", "acme-1").is_err());
    // Even rewriting the reference field cannot rescue the swapped HMAC.
    let mut swapped: Value = serde_json::from_slice(&beta_bytes).unwrap();
    swapped["reference"] = Value::String(publisher_reference("acme", "acme-1").unwrap());
    fs::write(&path, serde_json::to_vec_pretty(&swapped).unwrap()).unwrap();
    assert!(store.get_publisher("acme", "acme-1").is_err());

    // Roll back acme-1 to its original valid revision after a newer revision exists.
    fs::write(&path, &original).unwrap();
    store
        .set_publisher_status("acme", "acme-1", PublisherStatus::Disabled, "operator", NOW)
        .unwrap();
    let path = trust_dir.path().join("trust/publishers/acme/acme-1.json");
    fs::write(&path, &original).unwrap();
    assert!(store.get_publisher("acme", "acme-1").is_err());
    drop(store);
    let reopened = PublisherTrustStore::open(trust_dir.path(), MASTER).unwrap();
    assert!(reopened.get_publisher("acme", "acme-1").is_err());
}

#[test]
fn tampered_install_receipt_and_payload_are_rejected_even_when_insecure() {
    let (signer, public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    approve(
        &mut store,
        "acme",
        "acme-1",
        public,
        scope("acme", "widget"),
    );
    let cache = tempfile::tempdir().unwrap();
    let sha1 = sha(b"receipt v1");
    let first = selection("widget", "acme/widget", "v1", &sha1);
    let (installer, active) = prefill(cache.path(), &first);
    let manifest = signed(&first, 1, "acme", "acme-1", &signer);
    let receipt = installer
        .acquire_trusted(&first, Some(&manifest), &mut store, NOW, true, true)
        .unwrap();
    let mut tampered: TrustedInstallReceipt = receipt.clone();
    tampered.sequence += 1;
    assert!(
        Installer::verify_launch_trusted(cache.path(), &first, &tampered, &mut store, NOW + 1)
            .is_err()
    );
    let mut bad_hmac = receipt.clone();
    bad_hmac.integrity = "00".repeat(32);
    assert!(
        Installer::verify_launch_trusted(cache.path(), &first, &bad_hmac, &mut store, NOW + 1)
            .is_err()
    );

    store
        .set_insecure_policy("widget", true, true, "operator", "allow insecure", NOW)
        .unwrap();
    fs::write(active.join("payload/bin/tool"), b"tampered payload").unwrap();
    assert!(
        Installer::verify_launch_trusted(cache.path(), &first, &receipt, &mut store, NOW + 2)
            .is_err()
    );
}

#[test]
fn namespace_isolation_rejects_tls_and_traversal_references() {
    assert!(validate_publisher_reference("trust/tls/ca/root").is_err());
    assert!(validate_insecure_policy_reference("trust/tls/ca").is_err());
    assert!(validate_publisher_reference("trust/publishers/a").is_err());
    assert!(validate_publisher_reference("trust/publishers/a/../b").is_err());
    assert!(validate_publisher_reference("trust/publishers//b").is_err());
    assert!(validate_publisher_reference("trust/publishers/a/b/c").is_err());
    assert!(validate_insecure_policy_reference("trust/policies/insecure/../x").is_err());
    assert!(publisher_reference("trust/tls", "key").is_err());
    assert!(insecure_policy_reference("trust/tls").is_err());

    let store = PublisherTrustStore::in_memory(MASTER);
    assert!(
        store
            .get_publisher_by_reference("trust/tls/ca/root")
            .is_err()
    );
    assert!(
        store
            .get_publisher_by_reference("trust/publishers/../x")
            .is_err()
    );
}

#[test]
fn insecure_policy_is_never_inherited_by_another_service_or_dependency() {
    let (signer, public) = keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    store
        .set_insecure_policy("widget", true, true, "operator", "widget only", NOW)
        .unwrap();
    approve(
        &mut store,
        "acme",
        "acme-1",
        public,
        scope("acme", "dependency"),
    );
    let cache = tempfile::tempdir().unwrap();
    let sha_widget = sha(b"widget unsigned");
    let widget = selection("widget", "acme/widget", "v1", &sha_widget);
    let (installer_widget, _) = prefill(cache.path(), &widget);
    installer_widget
        .acquire_trusted(&widget, None, &mut store, NOW, true, true)
        .unwrap();

    let sha_dep = sha(b"dependency unsigned");
    let dependency = selection("dependency", "acme/dependency", "v1", &sha_dep);
    let (installer_dep, _) = prefill(cache.path(), &dependency);
    assert!(
        installer_dep
            .acquire_trusted(&dependency, None, &mut store, NOW, true, true)
            .is_err()
    );

    let signed_dep = signed(&dependency, 1, "acme", "acme-1", &signer);
    let current = installer_dep
        .acquire_trusted(&dependency, Some(&signed_dep), &mut store, NOW, true, true)
        .unwrap();
    let sha_dep2 = sha(b"dependency unsigned update");
    let dependency2 = selection("dependency", "acme/dependency", "v2", &sha_dep2);
    let (installer_dep2, _) = prefill(cache.path(), &dependency2);
    assert!(
        installer_dep2
            .update_trusted(
                &current,
                &dependency2,
                None,
                None,
                &mut store,
                NOW + 1,
                true,
                true,
            )
            .is_err()
    );
    store
        .set_publisher_status(
            "acme",
            "acme-1",
            PublisherStatus::Revoked,
            "operator",
            NOW + 2,
        )
        .unwrap();
    assert!(
        Installer::verify_launch_trusted(cache.path(), &dependency, &current, &mut store, NOW + 3,)
            .is_err()
    );
    let _: Option<InsecurePolicyRecord> = store.get_insecure_policy("dependency").unwrap();
    assert!(store.get_insecure_policy("dependency").unwrap().is_none());
}
