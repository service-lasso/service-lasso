use lasso_catalog::trust::{
    PublisherCertKind, PublisherScope, PublisherTrustStore, ReleaseManifest, SignedReleaseManifest,
    scan_elf_binaries, verify_elf_binaries,
};
use lasso_catalog::x509::{
    OID_EC_P256, OID_EC_PUBLIC_KEY, OID_ECDSA_WITH_SHA256, OID_ED25519, OID_EKU_CODE_SIGNING,
    OID_EKU_SERVER_AUTH, parse_x509_der, verify_x509_chain,
};
use lasso_catalog::{Host, Installer, Receipt, Selection};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, Ed25519KeyPair, KeyPair};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const MASTER: [u8; 32] = [0x77; 32];
const NOW: u64 = 1_760_000_000;
const EXPIRES: u64 = 1_900_000_000;

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    if body.len() < 128 {
        out.push(body.len() as u8);
    } else if body.len() < 256 {
        out.push(0x81);
        out.push(body.len() as u8);
    } else {
        out.push(0x82);
        out.push((body.len() >> 8) as u8);
        out.push(body.len() as u8);
    }
    out.extend_from_slice(body);
    out
}

fn oid(dotted: &str) -> Vec<u8> {
    let parts: Vec<u64> = dotted.split('.').map(|p| p.parse().unwrap()).collect();
    let mut out = vec![(parts[0] * 40 + parts[1]) as u8];
    for &part in &parts[2..] {
        let mut stack = vec![(part & 0x7f) as u8];
        let mut remaining = part >> 7;
        while remaining > 0 {
            stack.push(((remaining & 0x7f) as u8) | 0x80);
            remaining >>= 7;
        }
        stack.reverse();
        out.extend(stack);
    }
    tlv(0x06, &out)
}

fn integer(bytes: &[u8]) -> Vec<u8> {
    let mut value = bytes.to_vec();
    if value.first().is_some_and(|b| b & 0x80 != 0) {
        value.insert(0, 0);
    }
    tlv(0x02, &value)
}

fn utf8(value: &str) -> Vec<u8> {
    tlv(0x0c, value.as_bytes())
}

fn bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut content = vec![0u8];
    content.extend_from_slice(bytes);
    tlv(0x03, &content)
}

fn validity_time(_prefix: &str, year: u32, month: u8, day: u8) -> Vec<u8> {
    if (1950..2050).contains(&year) {
        tlv(
            0x17,
            format!("{:02}{month:02}{day:02}000000Z", year % 100).as_bytes(),
        )
    } else {
        tlv(
            0x18,
            format!("{year:04}{month:02}{day:02}000000Z").as_bytes(),
        )
    }
}

fn name(cn: &str) -> Vec<u8> {
    let atv = tlv(0x30, &[oid("2.5.4.3"), utf8(cn)].concat());
    let rdn = tlv(0x31, &atv);
    tlv(0x30, &rdn)
}

fn algorithm_id(signature_oid: &str) -> Vec<u8> {
    tlv(0x30, &oid(signature_oid))
}

fn spki_ed25519(public_key: &[u8]) -> Vec<u8> {
    tlv(
        0x30,
        &[tlv(0x30, &oid(OID_ED25519)), bit_string(public_key)].concat(),
    )
}

fn spki_ec_p256(public_key: &[u8]) -> Vec<u8> {
    tlv(
        0x30,
        &[
            tlv(0x30, &[oid(OID_EC_PUBLIC_KEY), oid(OID_EC_P256)].concat()),
            bit_string(public_key),
        ]
        .concat(),
    )
}

fn extension(oid_value: &str, critical: bool, value: Vec<u8>) -> Vec<u8> {
    let mut body = oid(oid_value);
    if critical {
        body.extend(tlv(0x01, &[0xff]));
    }
    body.extend(tlv(0x04, &value));
    tlv(0x30, &body)
}

fn basic_constraints(is_ca: bool) -> Vec<u8> {
    if is_ca {
        tlv(0x30, &tlv(0x01, &[0xff]))
    } else {
        tlv(0x30, &[])
    }
}

fn key_usage(bit: u8) -> Vec<u8> {
    assert_ne!(bit, 0);
    tlv(0x03, &[bit.trailing_zeros() as u8, bit])
}

fn eku_extension(oids: &[&str]) -> Vec<u8> {
    let mut body = Vec::new();
    for entry in oids {
        body.extend(oid(entry));
    }
    tlv(0x30, &body)
}

#[allow(clippy::too_many_arguments)]
fn certificate_der(
    subject_cn: &str,
    issuer_cn: &str,
    serial: u8,
    not_before: Vec<u8>,
    not_after: Vec<u8>,
    spki: Vec<u8>,
    is_ca: bool,
    eku: Option<&[&str]>,
    signature_oid: &str,
    sign: &dyn Fn(&[u8]) -> Vec<u8>,
) -> Vec<u8> {
    let mut extensions = Vec::new();
    extensions.extend(extension("2.5.29.19", true, basic_constraints(is_ca)));
    extensions.extend(extension(
        "2.5.29.15",
        true,
        key_usage(if is_ca { 0x04 } else { 0x80 }),
    ));
    if let Some(oids) = eku {
        extensions.extend(extension("2.5.29.37", false, eku_extension(oids)));
    }
    let mut tbs = Vec::new();
    tbs.extend(tlv(0xa0, &integer(&[2])));
    tbs.extend(integer(&[serial]));
    tbs.extend(algorithm_id(signature_oid));
    tbs.extend(name(issuer_cn));
    tbs.extend(tlv(0x30, &[not_before, not_after].concat()));
    tbs.extend(name(subject_cn));
    tbs.extend(spki);
    tbs.extend(tlv(0xa3, &tlv(0x30, &extensions)));
    let tbs = tlv(0x30, &tbs);
    let signature = sign(&tbs);
    tlv(
        0x30,
        &[tbs, algorithm_id(signature_oid), bit_string(&signature)].concat(),
    )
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

fn pem(der: &[u8]) -> String {
    format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        base64_encode(der)
    )
}

fn ed_keypair() -> (Ed25519KeyPair, Vec<u8>) {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let public = keypair.public_key().as_ref().to_vec();
    (keypair, public)
}

struct Chain {
    leaf_key: Ed25519KeyPair,
    leaf_der: Vec<u8>,
    bundle_pem: String,
}

fn valid_chain(
    root_cn: &str,
    leaf_eku: &[&str],
    leaf_before: (u32, u8, u8),
    leaf_after: (u32, u8, u8),
) -> Chain {
    let (root_key, root_pub) = ed_keypair();
    let (inter_key, inter_pub) = ed_keypair();
    let (leaf_key, leaf_pub) = ed_keypair();
    let root_tbs_spki = spki_ed25519(&root_pub);
    let root_der = certificate_der(
        root_cn,
        root_cn,
        1,
        validity_time("", 2023, 1, 1),
        validity_time("", 2032, 1, 1),
        root_tbs_spki,
        true,
        None,
        OID_ED25519,
        &|tbs| root_key.sign(tbs).as_ref().to_vec(),
    );
    let inter_der = certificate_der(
        "Test Intermediate CA",
        root_cn,
        2,
        validity_time("", 2023, 1, 1),
        validity_time("", 2032, 1, 1),
        spki_ed25519(&inter_pub),
        true,
        None,
        OID_ED25519,
        &|tbs| root_key.sign(tbs).as_ref().to_vec(),
    );
    let leaf_der = certificate_der(
        "Acme Code Signing",
        "Test Intermediate CA",
        3,
        validity_time("", leaf_before.0, leaf_before.1, leaf_before.2),
        validity_time("", leaf_after.0, leaf_after.1, leaf_after.2),
        spki_ed25519(&leaf_pub),
        false,
        Some(leaf_eku),
        OID_ED25519,
        &|tbs| inter_key.sign(tbs).as_ref().to_vec(),
    );
    let bundle_pem = [pem(&leaf_der), pem(&inter_der), pem(&root_der)].concat();
    Chain {
        leaf_key,
        leaf_der,
        bundle_pem,
    }
}

fn scope(repo: &str, service: &str) -> PublisherScope {
    PublisherScope {
        repositories: vec![format!("{repo}/*")],
        service_ids: vec![service.into()],
    }
}

fn foreign_host() -> Host {
    if Host::current().platform == "linux" {
        Host {
            platform: "win32".into(),
            arch: "x64".into(),
        }
    } else {
        Host {
            platform: "linux".into(),
            arch: "x64".into(),
        }
    }
}

fn selection(service_id: &str, repo: &str, tag: &str, sha256: &str) -> Selection {
    selection_for_host(service_id, repo, tag, sha256, Host::current())
}

fn selection_for_host(
    service_id: &str,
    repo: &str,
    tag: &str,
    sha256: &str,
    host: Host,
) -> Selection {
    Selection {
        service_id: service_id.into(),
        version: tag.trim_start_matches('v').into(),
        host,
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

const ELF_PATH: &str = "lib/native.elf";

fn current_elf_machine() -> u16 {
    match Host::current().arch.as_str() {
        "arm64" => 183,
        "ia32" | "x86" => 3,
        _ => 62,
    }
}

fn elf_bytes(marker: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0u8; 64];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes[4] = 2;
    bytes[5] = 1;
    bytes[6] = 1;
    bytes[18..20].copy_from_slice(&current_elf_machine().to_le_bytes());
    for (index, byte) in marker.iter().enumerate() {
        bytes.push(*byte ^ (index as u8));
    }
    bytes
}

fn elf_command_path() -> &'static str {
    if Host::current().platform == "linux" {
        "bin/tool"
    } else {
        ELF_PATH
    }
}

fn elf_payload(elf: Vec<u8>) -> Vec<(&'static str, Vec<u8>)> {
    if Host::current().platform == "linux" {
        vec![("bin/tool", elf)]
    } else {
        vec![("bin/tool", b"#!/bin/sh\n".to_vec()), (ELF_PATH, elf)]
    }
}

fn prefill_with(
    root: &Path,
    selection: &Selection,
    files: &[(&str, Vec<u8>)],
) -> (Installer, PathBuf) {
    let installer = Installer::new(root).unwrap();
    let id = sha(&serde_json::to_vec(selection).unwrap());
    let active = fs::canonicalize(root).unwrap().join(&id);
    let mut inventory = BTreeMap::new();
    for (relative, bytes) in files {
        let path = active.join("payload").join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        inventory.insert((*relative).to_owned(), sha(bytes));
    }
    let command = active.join("payload/bin/tool");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&command, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let receipt = Receipt {
        selection: selection.clone(),
        sha256: selection.sha256.clone().unwrap(),
        size: 64,
        root: active.join("payload"),
        command,
        args: selection.args.clone(),
        reused: false,
        files: inventory,
    };
    fs::write(
        active.join("receipt.json"),
        serde_json::to_vec_pretty(&receipt).unwrap(),
    )
    .unwrap();
    (installer, active)
}

fn manifest(
    selection: &Selection,
    sequence: u64,
    elf: BTreeMap<String, String>,
) -> ReleaseManifest {
    ReleaseManifest {
        service_id: selection.service_id.clone(),
        version: selection.version.clone(),
        repository: selection.repo.clone(),
        asset: selection.asset_name.clone(),
        sha256: selection.sha256.clone().unwrap(),
        sequence,
        elf_binaries: elf,
    }
}

fn signed_with_leaf(
    selection: &Selection,
    sequence: u64,
    elf: BTreeMap<String, String>,
    publisher_id: &str,
    key_id: &str,
    chain: &Chain,
) -> SignedReleaseManifest {
    let manifest = manifest(selection, sequence, elf);
    let payload = manifest.payload_bytes().unwrap();
    let signature = chain.leaf_key.sign(&payload).as_ref().to_vec();
    SignedReleaseManifest::with_signature(manifest, publisher_id, key_id, signature)
}

#[test]
fn x509_code_signing_chain_approval_and_release_verification_succeed() {
    let chain = valid_chain(
        "Test Root CA",
        &[OID_EKU_CODE_SIGNING],
        (2023, 1, 1),
        (2032, 1, 1),
    );
    let parsed = parse_x509_der(&chain.leaf_der).unwrap();
    assert!(parsed.has_code_signing_eku());
    assert_eq!(parsed.subject, "CN=Acme Code Signing");
    assert_eq!(parsed.issuer, "CN=Test Intermediate CA");
    assert_eq!(parsed.serial, "03");
    let roots = lasso_catalog::x509::parse_pem_certificates(&chain.bundle_pem).unwrap();
    let certs: Vec<_> = roots
        .iter()
        .map(|der| parse_x509_der(der).unwrap())
        .collect();
    assert!(verify_x509_chain(&certs[0], &certs[1..2], &certs[2..], NOW).is_ok());

    let mut store = PublisherTrustStore::in_memory(MASTER);
    let record = store
        .import_publisher_certificate(
            "acme",
            "Acme",
            "x509-1",
            &chain.bundle_pem,
            scope("acme", "widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
    assert_eq!(record.cert_kind, PublisherCertKind::X509CodeSigning);
    assert_eq!(record.fingerprint, parsed.fingerprint);
    assert_eq!(
        record.spki_fingerprint.as_deref(),
        Some(parsed.spki_fingerprint.as_str())
    );
    assert_eq!(record.subject.as_deref(), Some("CN=Acme Code Signing"));

    let digest = sha(b"payload");
    let sel = selection("widget", "acme/widget", "v1", &digest);
    let signed = signed_with_leaf(&sel, 1, BTreeMap::new(), "acme", "x509-1", &chain);
    let cache = tempfile::tempdir().unwrap();
    let (installer, _) = prefill_with(cache.path(), &sel, &[("bin/tool", b"#!/bin/sh\n".to_vec())]);
    let receipt = installer
        .acquire_trusted(&sel, Some(&signed), &mut store, NOW, true, true)
        .unwrap();
    assert_eq!(receipt.publisher_id.as_deref(), Some("acme"));
    assert_eq!(
        receipt.cert_fingerprint.as_deref(),
        Some(parsed.fingerprint.as_str())
    );
    assert!(receipt.spki_fingerprint.is_some());
}

#[test]
fn x509_negative_wrong_eku_expiry_chain_and_continuity_fail_closed() {
    let mut store = PublisherTrustStore::in_memory(MASTER);
    let wrong_eku = valid_chain(
        "Test Root CA",
        &[OID_EKU_SERVER_AUTH],
        (2023, 1, 1),
        (2032, 1, 1),
    );
    assert!(
        store
            .import_publisher_certificate(
                "wrong-eku",
                "Wrong",
                "k1",
                &wrong_eku.bundle_pem,
                scope("acme", "widget"),
                0,
                EXPIRES,
                "operator",
                NOW,
            )
            .is_err()
    );

    let expired = valid_chain(
        "Test Root CA",
        &[OID_EKU_CODE_SIGNING],
        (2023, 1, 1),
        (2024, 1, 1),
    );
    assert!(
        store
            .import_publisher_certificate(
                "expired",
                "Expired",
                "k1",
                &expired.bundle_pem,
                scope("acme", "widget"),
                0,
                EXPIRES,
                "operator",
                NOW,
            )
            .is_err()
    );
    let future = valid_chain(
        "Test Root CA",
        &[OID_EKU_CODE_SIGNING],
        (2030, 1, 1),
        (2032, 1, 1),
    );
    assert!(
        store
            .import_publisher_certificate(
                "future",
                "Future",
                "k1",
                &future.bundle_pem,
                scope("acme", "widget"),
                0,
                EXPIRES,
                "operator",
                NOW,
            )
            .is_err()
    );

    // Broken chain: leaf issued by a different intermediate than the included one.
    let (root_key, _) = ed_keypair();
    let (other_inter_key, _) = ed_keypair();
    let (_, inter_pub) = ed_keypair();
    let (leaf_key, leaf_pub) = ed_keypair();
    let root_der = certificate_der(
        "Broken Root",
        "Broken Root",
        1,
        validity_time("", 2023, 1, 1),
        validity_time("", 2032, 1, 1),
        spki_ed25519(&{
            let (_, p) = ed_keypair();
            p
        }),
        true,
        None,
        OID_ED25519,
        &|tbs| root_key.sign(tbs).as_ref().to_vec(),
    );
    let inter_der = certificate_der(
        "Broken Intermediate",
        "Broken Root",
        2,
        validity_time("", 2023, 1, 1),
        validity_time("", 2032, 1, 1),
        spki_ed25519(&inter_pub),
        true,
        None,
        OID_ED25519,
        &|tbs| root_key.sign(tbs).as_ref().to_vec(),
    );
    let leaf_der = certificate_der(
        "Broken Leaf",
        "Broken Intermediate",
        3,
        validity_time("", 2023, 1, 1),
        validity_time("", 2032, 1, 1),
        spki_ed25519(&leaf_pub),
        false,
        Some(&[OID_EKU_CODE_SIGNING]),
        OID_ED25519,
        &|tbs| other_inter_key.sign(tbs).as_ref().to_vec(),
    );
    let bundle = [pem(&leaf_der), pem(&inter_der), pem(&root_der)].concat();
    assert!(
        store
            .import_publisher_certificate(
                "broken",
                "Broken",
                "k1",
                &bundle,
                scope("acme", "widget"),
                0,
                EXPIRES,
                "operator",
                NOW,
            )
            .is_err()
    );
    let _ = leaf_key;

    // Continuity: approved certificate change without rotation blocks updates.
    let first = valid_chain(
        "Test Root CA",
        &[OID_EKU_CODE_SIGNING],
        (2023, 1, 1),
        (2032, 1, 1),
    );
    let second = valid_chain(
        "Test Root CA",
        &[OID_EKU_CODE_SIGNING],
        (2023, 1, 1),
        (2032, 1, 1),
    );
    store
        .import_publisher_certificate(
            "acme",
            "Acme",
            "x509-1",
            &first.bundle_pem,
            scope("acme", "widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
    let digest1 = sha(b"v1");
    let sel1 = selection("widget", "acme/widget", "v1", &digest1);
    let signed1 = signed_with_leaf(&sel1, 1, BTreeMap::new(), "acme", "x509-1", &first);
    let cache1 = tempfile::tempdir().unwrap();
    let (installer1, _) = prefill_with(
        cache1.path(),
        &sel1,
        &[("bin/tool", b"#!/bin/sh\n".to_vec())],
    );
    let receipt1 = installer1
        .acquire_trusted(&sel1, Some(&signed1), &mut store, NOW, true, true)
        .unwrap();

    // Re-approve the same key id with a different certificate without rotation metadata.
    store
        .import_publisher_certificate(
            "acme",
            "Acme",
            "x509-1",
            &second.bundle_pem,
            scope("acme", "widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
    let digest2 = sha(b"v2");
    let sel2 = selection("widget", "acme/widget", "v2", &digest2);
    let signed2 = signed_with_leaf(&sel2, 2, BTreeMap::new(), "acme", "x509-1", &second);
    let cache2 = tempfile::tempdir().unwrap();
    let (installer2, _) = prefill_with(
        cache2.path(),
        &sel2,
        &[("bin/tool", b"#!/bin/sh\n".to_vec())],
    );
    let rejected = installer2.update_trusted(
        &receipt1,
        &sel2,
        Some(&signed2),
        None,
        &mut store,
        NOW + 1,
        true,
        true,
    );
    assert!(rejected.is_err());
}

#[test]
fn x509_rotation_update_and_ecdsa_chain_are_supported() {
    let first = valid_chain(
        "Test Root CA",
        &[OID_EKU_CODE_SIGNING],
        (2023, 1, 1),
        (2032, 1, 1),
    );
    let second = valid_chain(
        "Test Root CA",
        &[OID_EKU_CODE_SIGNING],
        (2023, 1, 1),
        (2032, 1, 1),
    );
    let mut store = PublisherTrustStore::in_memory(MASTER);
    let first_record = store
        .import_publisher_certificate(
            "acme",
            "Acme",
            "x509-1",
            &first.bundle_pem,
            scope("acme", "widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
    let digest1 = sha(b"rotation v1");
    let sel1 = selection("widget", "acme/widget", "v1", &digest1);
    let signed1 = signed_with_leaf(&sel1, 1, BTreeMap::new(), "acme", "x509-1", &first);
    let cache1 = tempfile::tempdir().unwrap();
    let (installer1, _) = prefill_with(
        cache1.path(),
        &sel1,
        &[("bin/tool", b"#!/bin/sh\n".to_vec())],
    );
    let receipt1 = installer1
        .acquire_trusted(&sel1, Some(&signed1), &mut store, NOW, true, true)
        .unwrap();
    store
        .rotate_publisher_certificate(
            "acme",
            "Acme",
            "x509-2",
            &second.bundle_pem,
            scope("acme", "widget"),
            0,
            EXPIRES,
            "operator",
            &first_record.fingerprint,
            NOW + 1,
        )
        .unwrap();
    let digest2 = sha(b"rotation v2");
    let sel2 = selection("widget", "acme/widget", "v2", &digest2);
    let signed2 = signed_with_leaf(&sel2, 2, BTreeMap::new(), "acme", "x509-2", &second);
    let cache2 = tempfile::tempdir().unwrap();
    let (installer2, _) = prefill_with(
        cache2.path(),
        &sel2,
        &[("bin/tool", b"#!/bin/sh\n".to_vec())],
    );
    let updated = installer2
        .update_trusted(
            &receipt1,
            &sel2,
            Some(&signed2),
            None,
            &mut store,
            NOW + 2,
            true,
            true,
        )
        .unwrap();
    assert_eq!(updated.key_id.as_deref(), Some("x509-2"));

    // ECDSA P-256 chain signs a release manifest.
    let rng = SystemRandom::new();
    let root_pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
    let root_key =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, root_pkcs8.as_ref(), &rng)
            .unwrap();
    let leaf_pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
    let leaf_key =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, leaf_pkcs8.as_ref(), &rng)
            .unwrap();
    let root_pub = root_key.public_key().as_ref().to_vec();
    let leaf_pub = leaf_key.public_key().as_ref().to_vec();
    let root_der = certificate_der(
        "EC Root CA",
        "EC Root CA",
        1,
        validity_time("", 2023, 1, 1),
        validity_time("", 2032, 1, 1),
        spki_ec_p256(&root_pub),
        true,
        None,
        OID_ECDSA_WITH_SHA256,
        &|tbs| root_key.sign(&rng, tbs).unwrap().as_ref().to_vec(),
    );
    let leaf_der = certificate_der(
        "EC Code Signing",
        "EC Root CA",
        2,
        validity_time("", 2023, 1, 1),
        validity_time("", 2032, 1, 1),
        spki_ec_p256(&leaf_pub),
        false,
        Some(&[OID_EKU_CODE_SIGNING]),
        OID_ECDSA_WITH_SHA256,
        &|tbs| root_key.sign(&rng, tbs).unwrap().as_ref().to_vec(),
    );
    let ec_bundle = [pem(&leaf_der), pem(&root_der)].concat();
    let ec_record = store
        .import_publisher_certificate(
            "ec-acme",
            "EC Acme",
            "ec-1",
            &ec_bundle,
            scope("acme", "ec-widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
    assert_eq!(ec_record.subject.as_deref(), Some("CN=EC Code Signing"));
    let digest = sha(b"ec payload");
    let sel = selection("ec-widget", "acme/ec-widget", "v1", &digest);
    let manifest = manifest(&sel, 1, BTreeMap::new());
    let payload = manifest.payload_bytes().unwrap();
    let signature = leaf_key.sign(&rng, &payload).unwrap().as_ref().to_vec();
    let signed = SignedReleaseManifest::with_signature(manifest, "ec-acme", "ec-1", signature);
    let cache = tempfile::tempdir().unwrap();
    let (installer, _) = prefill_with(cache.path(), &sel, &[("bin/tool", b"#!/bin/sh\n".to_vec())]);
    installer
        .acquire_trusted(&sel, Some(&signed), &mut store, NOW, true, true)
        .unwrap();
}

#[test]
fn elf_binaries_verify_for_ed25519_and_x509_signed_manifests() {
    let (ed_key, ed_public) = ed_keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    store
        .approve_by_fingerprint(
            "ed",
            "ED",
            "ed-1",
            &ed_public,
            &sha(&ed_public),
            scope("acme", "ed-widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
    let elf = elf_bytes(b"valid binary");
    let elf_digest = sha(&elf);
    let digest = sha(b"ed elf archive");
    let sel = selection("ed-widget", "acme/ed-widget", "v1", &digest);
    let elf_map = BTreeMap::from([(elf_command_path().to_owned(), elf_digest.clone())]);
    let m = manifest(&sel, 1, elf_map.clone());
    let payload = m.payload_bytes().unwrap();
    let signed = SignedReleaseManifest::sign(m, "ed", "ed-1", &ed_key).unwrap();
    assert_eq!(signed.manifest.payload_bytes().unwrap(), payload);
    let cache = tempfile::tempdir().unwrap();
    let (installer, active) = prefill_with(cache.path(), &sel, &elf_payload(elf.clone()));
    let receipt = installer
        .acquire_trusted(&sel, Some(&signed), &mut store, NOW, true, true)
        .unwrap();
    assert_eq!(receipt.elf_binaries, elf_map);
    assert_eq!(scan_elf_binaries(&active.join("payload")).unwrap(), elf_map);
    let decision =
        Installer::verify_launch_trusted(cache.path(), &sel, &receipt, &mut store, NOW + 1)
            .unwrap();
    assert!(decision.allowed && !decision.insecure);

    // X.509 signed manifest and ELF inventory.
    let chain = valid_chain(
        "Test Root CA",
        &[OID_EKU_CODE_SIGNING],
        (2023, 1, 1),
        (2032, 1, 1),
    );
    let mut xstore = PublisherTrustStore::in_memory(MASTER);
    xstore
        .import_publisher_certificate(
            "xacme",
            "X Acme",
            "x1",
            &chain.bundle_pem,
            scope("acme", "x-widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
    let xsel = selection("x-widget", "acme/x-widget", "v1", &sha(b"x elf archive"));
    let xsigned = signed_with_leaf(
        &xsel,
        1,
        BTreeMap::from([(elf_command_path().to_owned(), sha(&elf))]),
        "xacme",
        "x1",
        &chain,
    );
    let xcache = tempfile::tempdir().unwrap();
    let (xinstaller, xactive) = prefill_with(xcache.path(), &xsel, &elf_payload(elf.clone()));
    let xreceipt = xinstaller
        .acquire_trusted(&xsel, Some(&xsigned), &mut xstore, NOW, true, true)
        .unwrap();
    assert!(xreceipt.cert_fingerprint.is_some());
    assert!(verify_elf_binaries(&xactive.join("payload"), &xreceipt.elf_binaries).is_ok());
}

#[test]
fn elf_tamper_unlisted_unsigned_and_insecure_override_with_audit() {
    let (ed_key, ed_public) = ed_keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    store
        .approve_by_fingerprint(
            "ed",
            "ED",
            "ed-1",
            &ed_public,
            &sha(&ed_public),
            scope("acme", "widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
    let elf = elf_bytes(b"original");
    let expected = BTreeMap::from([(elf_command_path().to_owned(), sha(&elf))]);

    // Tampered ELF (manifest expects original bytes, payload has modified bytes).
    let digest = sha(b"tampered archive");
    let sel = selection("widget", "acme/widget", "v1", &digest);
    let signed =
        SignedReleaseManifest::sign(manifest(&sel, 1, expected.clone()), "ed", "ed-1", &ed_key)
            .unwrap();
    let cache = tempfile::tempdir().unwrap();
    let (installer, _) = prefill_with(cache.path(), &sel, &elf_payload(elf_bytes(b"tampered")));
    assert!(
        installer
            .acquire_trusted(&sel, Some(&signed), &mut store, NOW, true, true)
            .is_err()
    );

    // Unlisted ELF in payload.
    let sel_unlisted = selection("widget", "acme/widget", "v2", &sha(b"unlisted archive"));
    let signed_unlisted = SignedReleaseManifest::sign(
        manifest(&sel_unlisted, 2, BTreeMap::new()),
        "ed",
        "ed-1",
        &ed_key,
    )
    .unwrap();
    let cache_unlisted = tempfile::tempdir().unwrap();
    let (installer_unlisted, _) = prefill_with(
        cache_unlisted.path(),
        &sel_unlisted,
        &elf_payload(elf.clone()),
    );
    assert!(
        installer_unlisted
            .acquire_trusted(
                &sel_unlisted,
                Some(&signed_unlisted),
                &mut store,
                NOW,
                true,
                true
            )
            .is_err()
    );

    // Unsigned / missing signature manifest.
    let sel_unsigned = selection("widget", "acme/widget", "v3", &sha(b"unsigned archive"));
    let mut unsigned = manifest(&sel_unsigned, 3, expected.clone());
    unsigned.sequence = 3;
    let unsigned_signed = SignedReleaseManifest::with_signature(unsigned, "ed", "ed-1", Vec::new());
    let cache_unsigned = tempfile::tempdir().unwrap();
    let (installer_unsigned, _) = prefill_with(
        cache_unsigned.path(),
        &sel_unsigned,
        &elf_payload(elf.clone()),
    );
    assert!(
        installer_unsigned
            .acquire_trusted(
                &sel_unsigned,
                Some(&unsigned_signed),
                &mut store,
                NOW,
                true,
                true
            )
            .is_err()
    );

    // Explicit allowInsecureExecution allows tampered ELF install/launch and audits the bypass.
    store
        .set_insecure_policy("widget", true, true, "operator", "fixture bypass", NOW)
        .unwrap();
    let sel_bypass = selection("widget", "acme/widget", "v4", &sha(b"bypass archive"));
    let signed_bypass = SignedReleaseManifest::sign(
        manifest(&sel_bypass, 4, expected.clone()),
        "ed",
        "ed-1",
        &ed_key,
    )
    .unwrap();
    let cache_bypass = tempfile::tempdir().unwrap();
    let (installer_bypass, _) = prefill_with(
        cache_bypass.path(),
        &sel_bypass,
        &elf_payload(elf_bytes(b"tampered")),
    );
    let receipt = installer_bypass
        .acquire_trusted(
            &sel_bypass,
            Some(&signed_bypass),
            &mut store,
            NOW,
            true,
            true,
        )
        .unwrap();
    assert!(
        store
            .audit_events()
            .iter()
            .any(|event| event.action == "trust.elf.insecure")
    );
    let launch = Installer::verify_launch_trusted(
        cache_bypass.path(),
        &sel_bypass,
        &receipt,
        &mut store,
        NOW + 1,
    )
    .unwrap();
    assert!(launch.allowed && launch.insecure);
    assert!(
        store
            .audit_events()
            .iter()
            .filter(|event| event.action == "trust.elf.insecure")
            .count()
            >= 2
    );
}

#[test]
fn foreign_host_selection_is_rejected() {
    let (ed_key, ed_public) = ed_keypair();
    let mut store = PublisherTrustStore::in_memory(MASTER);
    store
        .approve_by_fingerprint(
            "ed",
            "ED",
            "ed-1",
            &ed_public,
            &sha(&ed_public),
            scope("acme", "widget"),
            0,
            EXPIRES,
            "operator",
            NOW,
        )
        .unwrap();
    let host = foreign_host();
    assert_ne!(host, Host::current());
    let sel = selection_for_host(
        "widget",
        "acme/widget",
        "v1",
        &sha(b"foreign host archive"),
        host,
    );
    let signed =
        SignedReleaseManifest::sign(manifest(&sel, 1, BTreeMap::new()), "ed", "ed-1", &ed_key)
            .unwrap();
    let cache = tempfile::tempdir().unwrap();
    let (installer, _) = prefill_with(cache.path(), &sel, &[("bin/tool", b"#!/bin/sh\n".to_vec())]);
    let cached = Installer::verify_cached(cache.path(), &sel).unwrap_err();
    assert!(
        cached.to_string().contains("artifact host differs"),
        "{cached}"
    );
    let acquired = installer
        .acquire_trusted(&sel, Some(&signed), &mut store, NOW, true, true)
        .unwrap_err();
    assert!(
        acquired
            .to_string()
            .contains("artifact host differs from current process"),
        "{acquired}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn fixture_key_usage_is_accepted_by_openssl() {
    use std::process::Command;
    let chain = valid_chain(
        "Test Root CA",
        &[OID_EKU_CODE_SIGNING],
        (2024, 1, 1),
        (2030, 1, 1),
    );
    let directory = tempfile::tempdir().unwrap();
    let bundle = directory.path().join("chain.pem");
    fs::write(&bundle, &chain.bundle_pem).unwrap();
    let parts: Vec<_> = chain
        .bundle_pem
        .split_inclusive("-----END CERTIFICATE-----\n")
        .filter(|p| p.contains("BEGIN CERTIFICATE"))
        .collect();
    assert_eq!(parts.len(), 3);
    for (idx, expected) in [
        (0, "Digital Signature"),
        (1, "Certificate Sign"),
        (2, "Certificate Sign"),
    ] {
        let path = directory.path().join(format!("cert-{idx}.pem"));
        fs::write(&path, parts[idx]).unwrap();
        let out = Command::new("openssl")
            .args(["x509", "-in"])
            .arg(&path)
            .args(["-noout", "-text"])
            .output()
            .expect("openssl required for interoperability regression");
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(
            text.contains(expected),
            "missing {expected} in certificate KeyUsage"
        );
    }
    // DER named-bit lists must not claim that a set bit is unused.
    for bit in [0x80u8, 0x04] {
        let usage = key_usage(bit);
        assert_eq!(usage[2], bit.trailing_zeros() as u8);
        assert_eq!(usage[3] & ((1 << usage[2]) - 1), 0);
    }
}
