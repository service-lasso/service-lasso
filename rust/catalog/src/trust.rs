//! Publisher certificate approval, signed release verification, and per-service
//! insecure execution/update policy for the native catalog. SPEC-2759.
use crate::x509::verify_message_with_certificate;
pub use crate::x509::{
    OID_EKU_CODE_SIGNING, VerifiedChain, X509Certificate, parse_certificate_bundle,
    parse_pem_certificate, parse_pem_certificates, parse_x509_der, verify_x509_chain,
};
use crate::{Result, Selection, invalid, pin};
use ring::hmac;
use ring::signature::{ED25519, Ed25519KeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const PUBLISHER_NAMESPACE_PREFIX: &str = "trust/publishers/";
pub const INSECURE_POLICY_NAMESPACE_PREFIX: &str = "trust/policies/insecure/";
pub const BUILT_IN_PUBLISHER_ID: &str = "service-lasso";
pub const BUILT_IN_PUBLISHER_KEY_ID: &str = "service-lasso-release-v1";
pub const BUILT_IN_PUBLISHER_DISPLAY_NAME: &str = "Service Lasso";
/// Pinned official publisher key. Private key material is never distributed.
pub const BUILT_IN_PUBLISHER_PUBLIC_KEY: [u8; 32] = [
    0x1e, 0x72, 0x0a, 0xf1, 0xba, 0x19, 0x03, 0xa0, 0x02, 0x93, 0x13, 0xb7, 0xe9, 0xed, 0x8b, 0x8e,
    0xc8, 0x61, 0x62, 0x48, 0x2a, 0xf3, 0xcd, 0xe0, 0x55, 0xd3, 0x0b, 0xd0, 0x08, 0x82, 0xa4, 0x02,
];
const BUILT_IN_VALID_FROM: u64 = 0;
const BUILT_IN_EXPIRES_AT: u64 = 4_102_444_800;
const PUBLISHER_HMAC_DOMAIN: &str = "service-lasso.trust.publisher-record.v1";
const POLICY_HMAC_DOMAIN: &str = "service-lasso.trust.insecure-policy.v1";
const RECEIPT_HMAC_DOMAIN: &str = "service-lasso.trust.install-receipt.v1";
const AUDIT_CHAIN_ID: &str = "service-lasso-trust-audit-v1";
const MAX_RECORD_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PublisherStatus {
    Active,
    Disabled,
    Revoked,
}
impl PublisherStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Disabled => "disabled",
            Self::Revoked => "revoked",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalMethod {
    BuiltIn,
    FingerprintConfirmed,
    ImportedCert,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PublisherCertKind {
    #[default]
    Ed25519,
    X509CodeSigning,
}

impl PublisherCertKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ed25519 => "ed25519",
            Self::X509CodeSigning => "x509_code_signing",
        }
    }

    fn is_default_ed25519(&self) -> bool {
        *self == Self::Ed25519
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublisherScope {
    pub repositories: Vec<String>,
    pub service_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublisherApproval {
    pub approved_at: u64,
    pub approved_by: String,
    pub approval_method: ApprovalMethod,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublisherRecord {
    pub publisher_id: String,
    pub display_name: String,
    pub key_id: String,
    pub public_key: [u8; 32],
    pub fingerprint: String,
    pub scope: PublisherScope,
    pub valid_from: u64,
    pub expires_at: u64,
    pub status: PublisherStatus,
    pub approval: PublisherApproval,
    pub rotated_from_key_id: Option<String>,
    pub revision: u64,
    #[serde(
        default,
        alias = "cert_kind",
        skip_serializing_if = "PublisherCertKind::is_default_ed25519"
    )]
    pub cert_kind: PublisherCertKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_der: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub certificate_chain_der: Vec<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eku: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spki_fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotated_from_fingerprint: Option<String>,
}

impl PublisherRecord {
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn is_active(&self) -> bool {
        self.status == PublisherStatus::Active
    }

    pub fn is_valid_at(&self, now_unix: u64) -> bool {
        self.valid_from <= now_unix && now_unix <= self.expires_at
    }

    pub fn matches_scope(&self, repository: &str, service_id: &str) -> bool {
        scope_matches(&self.scope.repositories, repository)
            && scope_matches(&self.scope.service_ids, service_id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InsecurePolicyRecord {
    pub service_id: String,
    pub allow_insecure_execution: bool,
    pub allow_insecure_updates: bool,
    pub actor: String,
    pub timestamp: u64,
    pub reason: String,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InsecureWarningStatus {
    pub service_id: String,
    pub allow_insecure_execution: bool,
    pub allow_insecure_updates: bool,
    pub warning: bool,
    pub actor: String,
    pub timestamp: u64,
    pub reason: String,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReleaseManifest {
    pub service_id: String,
    pub version: String,
    pub repository: String,
    pub asset: String,
    pub sha256: String,
    pub sequence: u64,
    #[serde(
        default,
        rename = "elf_binaries",
        alias = "elfBinaries",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub elf_binaries: BTreeMap<String, String>,
}

impl ReleaseManifest {
    pub fn payload_bytes(&self) -> Result<Vec<u8>> {
        canonical_json(self)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SignedReleaseManifest {
    pub manifest: ReleaseManifest,
    pub publisher_id: String,
    pub key_id: String,
    pub signature: Vec<u8>,
}

impl SignedReleaseManifest {
    pub fn sign(
        manifest: ReleaseManifest,
        publisher_id: impl Into<String>,
        key_id: impl Into<String>,
        keypair: &Ed25519KeyPair,
    ) -> Result<Self> {
        let payload = manifest.payload_bytes()?;
        Ok(Self::with_signature(
            manifest,
            publisher_id,
            key_id,
            keypair.sign(&payload).as_ref().to_vec(),
        ))
    }

    pub fn with_signature(
        manifest: ReleaseManifest,
        publisher_id: impl Into<String>,
        key_id: impl Into<String>,
        signature: Vec<u8>,
    ) -> Self {
        Self {
            manifest,
            publisher_id: publisher_id.into(),
            key_id: key_id.into(),
            signature,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeyRotationStatement {
    pub publisher_id: String,
    pub old_key_id: String,
    pub new_key_id: String,
    pub new_public_key: [u8; 32],
    pub scope: PublisherScope,
    pub valid_from: u64,
    pub expires_at: u64,
    pub sequence: u64,
    pub issued_at: u64,
    pub signature: Vec<u8>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct KeyRotationBody<'a> {
    publisher_id: &'a str,
    old_key_id: &'a str,
    new_key_id: &'a str,
    new_public_key: [u8; 32],
    scope: &'a PublisherScope,
    valid_from: u64,
    expires_at: u64,
    sequence: u64,
    issued_at: u64,
}

impl KeyRotationStatement {
    pub fn payload_bytes(&self) -> Result<Vec<u8>> {
        canonical_json(&KeyRotationBody {
            publisher_id: &self.publisher_id,
            old_key_id: &self.old_key_id,
            new_key_id: &self.new_key_id,
            new_public_key: self.new_public_key,
            scope: &self.scope,
            valid_from: self.valid_from,
            expires_at: self.expires_at,
            sequence: self.sequence,
            issued_at: self.issued_at,
        })
    }

    pub fn sign(&mut self, keypair: &Ed25519KeyPair) -> Result<()> {
        let payload = self.payload_bytes()?;
        self.signature = keypair.sign(&payload).as_ref().to_vec();
        Ok(())
    }

    pub fn verify_signature(&self, public_key: &[u8; 32]) -> Result<()> {
        if self.signature.len() != 64 {
            return Err(invalid("missing rotation signature"));
        }
        UnparsedPublicKey::new(&ED25519, public_key)
            .verify(&self.payload_bytes()?, &self.signature)
            .map_err(|_| invalid("invalid key rotation signature"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrustedInstallReceipt {
    pub service_id: String,
    pub version: String,
    pub repository: String,
    pub asset: String,
    pub sha256: String,
    pub size: u64,
    pub cache_id: String,
    pub files: BTreeMap<String, String>,
    pub payload_digest: String,
    pub publisher_id: Option<String>,
    pub key_id: Option<String>,
    pub sequence: u64,
    pub insecure_execution: bool,
    pub installed_at: u64,
    pub integrity: String,
    #[serde(
        default,
        rename = "elf_binaries",
        alias = "elfBinaries",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub elf_binaries: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cert_fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spki_fingerprint: Option<String>,
}

pub type TrustedReceipt = TrustedInstallReceipt;

impl TrustedInstallReceipt {
    pub fn is_signed_and_trusted(&self) -> bool {
        self.publisher_id.is_some() && self.key_id.is_some() && !self.insecure_execution
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LaunchDecision {
    pub allowed: bool,
    pub service_id: String,
    pub publisher_id: Option<String>,
    pub key_id: Option<String>,
    pub insecure: bool,
    pub command: PathBuf,
    pub payload_digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TrustAuditEvent {
    pub id: String,
    pub timestamp: String,
    #[serde(skip)]
    pub timestamp_unix: u64,
    pub source: String,
    pub action: String,
    pub actor: String,
    pub outcome: String,
    pub status_code: u16,
    pub summary: String,
    pub reason: Option<String>,
    pub correlation_id: String,
    pub related_revision_id: Option<String>,
    pub chain_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<BTreeMap<String, Value>>,
    #[serde(default)]
    pub sequence: u64,
    #[serde(default)]
    pub previous_hash: Option<String>,
    #[serde(default)]
    pub event_hash: String,
    #[serde(default = "verified_chain_status")]
    pub chain_status: String,
}

fn verified_chain_status() -> String {
    "verified".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PublisherEnvelope {
    reference: String,
    revision: u64,
    record: PublisherRecord,
    integrity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PolicyEnvelope {
    reference: String,
    revision: u64,
    record: InsecurePolicyRecord,
    integrity: String,
}

/// Deterministic canonical JSON. Object keys are sorted recursively so field
/// declaration order can never alter signing or HMAC inputs.
pub fn canonical_json<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let value = serde_json::to_value(value)?;
    let mut out = Vec::new();
    write_canonical(&value, &mut out)?;
    Ok(out)
}

fn write_canonical(value: &Value, out: &mut Vec<u8>) -> Result<()> {
    match value {
        Value::Object(map) => {
            out.push(b'{');
            let mut keys: Vec<_> = map.keys().collect();
            keys.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                out.extend_from_slice(&serde_json::to_vec(key)?);
                out.push(b':');
                write_canonical(&map[key], out)?;
            }
            out.push(b'}');
        }
        Value::Array(values) => {
            out.push(b'[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write_canonical(value, out)?;
            }
            out.push(b']');
        }
        _ => out.extend_from_slice(&serde_json::to_vec(value)?),
    }
    Ok(())
}

fn valid_reference_segment(segment: &str, allow_at: bool) -> bool {
    !segment.is_empty()
        && segment.len() <= 128
        && !segment.starts_with('.')
        && !segment.ends_with('.')
        && segment != "."
        && segment != ".."
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b) || (allow_at && b == b'@'))
}

fn validate_scope(scope: &PublisherScope) -> Result<()> {
    if scope.repositories.is_empty() && scope.service_ids.is_empty() {
        return Err(invalid("empty publisher scope"));
    }
    for repository in &scope.repositories {
        if repository.is_empty()
            || repository.len() > 256
            || repository
                .bytes()
                .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
        {
            return Err(invalid("invalid repository scope"));
        }
        if let Some(prefix) = repository.strip_suffix('*') {
            let prefix = prefix.strip_suffix('/').unwrap_or(prefix);
            if let Some((owner, name)) = prefix.split_once('/') {
                if name.contains('/')
                    || !valid_reference_segment(owner, false)
                    || !valid_reference_segment(name, false)
                {
                    return Err(invalid("invalid repository scope"));
                }
            } else if !valid_reference_segment(prefix, false) {
                return Err(invalid("invalid repository scope"));
            }
        } else {
            let (owner, name) = repository
                .split_once('/')
                .ok_or_else(|| invalid("invalid repository scope"))?;
            if name.contains('/')
                || !valid_reference_segment(owner, false)
                || !valid_reference_segment(name, false)
            {
                return Err(invalid("invalid repository scope"));
            }
        }
    }
    for service in &scope.service_ids {
        if service != "*" {
            let value = service.strip_suffix('*').unwrap_or(service);
            if value.is_empty() || !valid_reference_segment(value, true) {
                return Err(invalid("invalid service scope"));
            }
        }
    }
    Ok(())
}

fn scope_matches(patterns: &[String], value: &str) -> bool {
    patterns.iter().any(|pattern| {
        if pattern == "*" {
            true
        } else if let Some(prefix) = pattern.strip_suffix('*') {
            value.starts_with(prefix)
        } else {
            pattern == value
        }
    })
}

pub fn validate_elf_manifest_entry(path: &str, digest: &str) -> Result<()> {
    if path.is_empty()
        || path.len() > 1024
        || path.starts_with('/')
        || path.contains('\\')
        || path.bytes().any(|b| b.is_ascii_control())
    {
        return Err(invalid("invalid ELF manifest path"));
    }
    for segment in path.split('/') {
        if segment.is_empty() || matches!(segment, "." | "..") {
            return Err(invalid("unsafe ELF manifest path"));
        }
    }
    if pin(digest)? != digest.to_ascii_lowercase() {
        return Err(invalid("invalid ELF manifest digest"));
    }
    Ok(())
}

/// Recursively discover Linux ELF binaries in an extracted payload. Returns a normalized
/// relative POSIX path -> lowercase SHA-256 map. Symlinks and traversal are rejected.
pub fn scan_elf_binaries(root: &Path) -> Result<BTreeMap<String, String>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path)?;
            if metadata.file_type().is_symlink() {
                return Err(invalid("payload symlink not allowed"));
            }
            if metadata.is_dir() {
                walk(root, &path, out)?;
                continue;
            }
            if !metadata.is_file() {
                return Err(invalid("unsupported payload file type"));
            }
            if out.len() >= 65_536 {
                return Err(invalid("ELF payload inventory exceeds limits"));
            }
            let relative = path
                .strip_prefix(root)?
                .components()
                .map(|component| {
                    component
                        .as_os_str()
                        .to_str()
                        .map(str::to_owned)
                        .ok_or_else(|| invalid("invalid payload filename"))
                })
                .collect::<Result<Vec<_>>>()?
                .join("/");
            for segment in relative.split('/') {
                if segment.is_empty() || matches!(segment, "." | "..") {
                    return Err(invalid("unsafe payload path"));
                }
            }
            let mut file = File::open(&path)?;
            let mut magic = [0u8; 4];
            let read = file.read(&mut magic)?;
            if read == 4 && magic == *b"\x7fELF" {
                let mut hasher = Sha256::new();
                hasher.update(magic);
                let mut buffer = [0u8; 65_536];
                loop {
                    let bytes = file.read(&mut buffer)?;
                    if bytes == 0 {
                        break;
                    }
                    hasher.update(&buffer[..bytes]);
                }
                out.insert(relative, format!("{:x}", hasher.finalize()));
            }
        }
        Ok(())
    }
    if fs::symlink_metadata(root).is_ok_and(|m| !m.is_dir() || m.file_type().is_symlink()) {
        return Err(invalid("payload root must be a real directory"));
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out)?;
    Ok(out)
}

fn hash_payload_file(root: &Path, relative: &str) -> Result<String> {
    validate_elf_manifest_entry(relative, &"0".repeat(64))?;
    let path = root.join(relative);
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(invalid("listed ELF binary is missing or not a file"));
    }
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 65_536];
    loop {
        let bytes = file.read(&mut buffer)?;
        if bytes == 0 {
            break;
        }
        hasher.update(&buffer[..bytes]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Verify every detected ELF binary against the signed manifest and ensure listed
/// entries resolve to matching files.
pub fn verify_elf_binaries(root: &Path, expected: &BTreeMap<String, String>) -> Result<()> {
    let detected = scan_elf_binaries(root)?;
    for (path, digest) in expected {
        validate_elf_manifest_entry(path, digest)?;
    }
    let mut problems = Vec::new();
    for (path, digest) in &detected {
        match expected.get(path) {
            None => problems.push(format!("unlisted ELF binary: {path}")),
            Some(expected_digest) if expected_digest != digest => {
                problems.push(format!("ELF binary digest mismatch: {path}"));
            }
            Some(_) => {}
        }
    }
    for (path, expected_digest) in expected {
        let actual = hash_payload_file(root, path)
            .map_err(|_| invalid(&format!("listed ELF binary missing: {path}")))?;
        if &actual != expected_digest
            && !problems
                .iter()
                .any(|problem| problem.ends_with(path.as_str()))
        {
            problems.push(format!("ELF binary digest mismatch: {path}"));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(invalid(&format!(
            "ELF verification failed: {}",
            problems.join("; ")
        )))
    }
}

pub fn verify_elf_manifest(root: &Path, expected: &BTreeMap<String, String>) -> Result<()> {
    verify_elf_binaries(root, expected)
}

pub fn scan_elf_payload(root: &Path) -> Result<BTreeMap<String, String>> {
    scan_elf_binaries(root)
}

pub fn publisher_reference(publisher_id: &str, key_id: &str) -> Result<String> {
    if !valid_reference_segment(publisher_id, false) || !valid_reference_segment(key_id, false) {
        return Err(invalid("invalid publisher reference"));
    }
    Ok(format!(
        "{PUBLISHER_NAMESPACE_PREFIX}{publisher_id}/{key_id}"
    ))
}

pub fn insecure_policy_reference(service_id: &str) -> Result<String> {
    if !valid_reference_segment(service_id, true) {
        return Err(invalid("invalid insecure policy reference"));
    }
    Ok(format!("{INSECURE_POLICY_NAMESPACE_PREFIX}{service_id}"))
}

pub fn validate_publisher_reference(reference: &str) -> Result<()> {
    let rest = reference
        .strip_prefix(PUBLISHER_NAMESPACE_PREFIX)
        .ok_or_else(|| invalid("publisher reference outside trust/publishers namespace"))?;
    let mut segments = rest.split('/');
    let publisher = segments
        .next()
        .ok_or_else(|| invalid("invalid publisher reference"))?;
    let key = segments
        .next()
        .ok_or_else(|| invalid("invalid publisher reference"))?;
    if segments.next().is_some()
        || !valid_reference_segment(publisher, false)
        || !valid_reference_segment(key, false)
    {
        return Err(invalid("invalid publisher reference"));
    }
    Ok(())
}

pub fn validate_insecure_policy_reference(reference: &str) -> Result<()> {
    let rest = reference
        .strip_prefix(INSECURE_POLICY_NAMESPACE_PREFIX)
        .ok_or_else(|| invalid("policy reference outside trust/policies/insecure namespace"))?;
    if rest.contains('/') || !valid_reference_segment(rest, true) {
        return Err(invalid("invalid insecure policy reference"));
    }
    Ok(())
}

fn derive_key(master_key: &[u8; 32], domain: &str) -> [u8; 32] {
    let key = hmac::Key::new(hmac::HMAC_SHA256, master_key);
    let tag = hmac::sign(&key, domain.as_bytes());
    let mut out = [0u8; 32];
    out.copy_from_slice(tag.as_ref());
    out
}

fn hmac_sign(key: &[u8; 32], message: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    let tag = hmac::sign(&key, message);
    hex_lower(tag.as_ref())
}

fn hmac_verify(key: &[u8; 32], message: &[u8], tag: &str) -> Result<()> {
    let tag = decode_hex_exact(tag, 32)?;
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    hmac::verify(&key, message, &tag).map_err(|_| invalid("trust record integrity check failed"))
}

fn decode_hex_exact(value: &str, bytes: usize) -> Result<Vec<u8>> {
    if value.len() != bytes * 2 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid("invalid hexadecimal value"));
    }
    let mut out = Vec::with_capacity(bytes);
    for pair in value.as_bytes().chunks(2) {
        let s = std::str::from_utf8(pair)?;
        out.push(u8::from_str_radix(s, 16)?);
    }
    Ok(out)
}

fn decode_hex_32(value: &str) -> Result<[u8; 32]> {
    let bytes = decode_hex_exact(value, 32)?;
    bytes
        .try_into()
        .map_err(|_| invalid("invalid 32-byte public key"))
}

fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn fingerprint(public_key: &[u8; 32]) -> String {
    hex_lower(&Sha256::digest(public_key))
}

fn base64_decode(input: &str) -> Result<Vec<u8>> {
    let mut values = Vec::new();
    for byte in input.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            values.push(64u8);
            continue;
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(invalid("invalid PEM base64")),
        };
        values.push(value);
    }
    if values.is_empty() || values.len() % 4 != 0 {
        return Err(invalid("invalid PEM base64 length"));
    }
    let mut out = Vec::new();
    let chunks = values.chunks(4);
    let total_chunks = chunks.len();
    for (index, chunk) in chunks.enumerate() {
        let last = index + 1 == total_chunks;
        let a = chunk[0];
        let b = chunk[1];
        if a == 64 || b == 64 {
            return Err(invalid("invalid PEM base64 padding"));
        }
        let c = chunk[2];
        let d = chunk[3];
        out.push((a << 2) | (b >> 4));
        if c == 64 {
            if !last || d != 64 {
                return Err(invalid("invalid PEM base64 padding"));
            }
            break;
        }
        out.push((b << 4) | (c >> 2));
        if d == 64 {
            if !last {
                return Err(invalid("invalid PEM base64 padding"));
            }
            break;
        }
        out.push((c << 6) | d);
    }
    Ok(out)
}

fn parse_public_key_material(material: &str) -> Result<[u8; 32]> {
    let trimmed = material.trim();
    if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return decode_hex_32(trimmed);
    }
    if trimmed.contains("-----BEGIN PUBLIC KEY-----") {
        let body = trimmed
            .split("-----BEGIN PUBLIC KEY-----")
            .nth(1)
            .and_then(|rest| rest.split("-----END PUBLIC KEY-----").next())
            .ok_or_else(|| invalid("invalid PEM public key"))?;
        let der = base64_decode(body)?;
        // SubjectPublicKeyInfo for Ed25519: SEQUENCE + AlgorithmIdentifier OID 1.3.101.112 + BIT STRING
        const PREFIX: [u8; 12] = [
            0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
        ];
        if der.len() != 44 || der[..12] != PREFIX {
            return Err(invalid("unsupported Ed25519 public key"));
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(&der[12..]);
        return Ok(key);
    }
    Err(invalid("unsupported Ed25519 public key encoding"))
}

fn publisher_integrity_message(
    reference: &str,
    revision: u64,
    record: &PublisherRecord,
) -> Result<Vec<u8>> {
    let mut message = Vec::new();
    message.extend_from_slice(b"publisher-record-v1");
    message.push(0);
    message.extend_from_slice(reference.as_bytes());
    message.push(0);
    message.extend_from_slice(&revision.to_be_bytes());
    message.push(0);
    message.extend_from_slice(&canonical_json(record)?);
    Ok(message)
}

fn policy_integrity_message(
    reference: &str,
    revision: u64,
    record: &InsecurePolicyRecord,
) -> Result<Vec<u8>> {
    let mut message = Vec::new();
    message.extend_from_slice(b"insecure-policy-v1");
    message.push(0);
    message.extend_from_slice(reference.as_bytes());
    message.push(0);
    message.extend_from_slice(&revision.to_be_bytes());
    message.push(0);
    message.extend_from_slice(&canonical_json(record)?);
    Ok(message)
}

fn receipt_integrity_message(receipt: &TrustedInstallReceipt) -> Result<Vec<u8>> {
    let mut record = receipt.clone();
    record.integrity.clear();
    let reference = format!(
        "install-receipt/{}/{}",
        receipt.service_id, receipt.cache_id
    );
    let mut message = Vec::new();
    message.extend_from_slice(b"install-receipt-v1");
    message.push(0);
    message.extend_from_slice(reference.as_bytes());
    message.push(0);
    message.extend_from_slice(&canonical_json(&record)?);
    Ok(message)
}

fn select_leaf_certificate(certificates: &[X509Certificate]) -> Result<&X509Certificate> {
    certificates
        .iter()
        .find(|certificate| certificate.has_code_signing_eku() && !certificate.is_ca)
        .or_else(|| {
            certificates
                .iter()
                .find(|certificate| certificate.has_code_signing_eku())
        })
        .ok_or_else(|| invalid("certificate bundle has no code-signing leaf certificate"))
}

fn build_chain_bundle(
    certificates: &[X509Certificate],
    leaf: &X509Certificate,
) -> Result<Vec<Vec<u8>>> {
    let chain: Vec<Vec<u8>> = certificates
        .iter()
        .filter(|certificate| certificate.der != leaf.der)
        .map(|certificate| certificate.der.clone())
        .collect();
    if chain.len() > 8 {
        return Err(invalid("x509 certificate chain exceeds maximum depth"));
    }
    Ok(chain)
}

fn parse_chain_certificates(chain_der: &[Vec<u8>]) -> Result<Vec<X509Certificate>> {
    if chain_der.len() > 8 {
        return Err(invalid("x509 certificate chain exceeds maximum depth"));
    }
    chain_der
        .iter()
        .map(|der| parse_x509_der(der))
        .collect::<Result<Vec<_>>>()
}

fn verify_chain_for_record(
    leaf: &X509Certificate,
    chain: &[X509Certificate],
    now_unix: u64,
) -> Result<()> {
    if chain.is_empty() {
        if leaf.is_self_issued() {
            verify_x509_chain(leaf, &[], std::slice::from_ref(leaf), now_unix)?;
        } else if !leaf.has_code_signing_eku() || !leaf.is_valid_at(now_unix) {
            return Err(invalid("leaf certificate is expired or not code-signing"));
        }
        return Ok(());
    }
    let roots: Vec<X509Certificate> = chain
        .iter()
        .filter(|certificate| certificate.is_self_issued() && certificate.is_ca)
        .cloned()
        .collect();
    if roots.is_empty() {
        let root = chain
            .last()
            .ok_or_else(|| invalid("x509 certificate chain is missing its root"))?
            .clone();
        if !root.is_ca || !root.has_key_cert_sign() {
            return Err(invalid("x509 certificate chain root is not a CA"));
        }
        let intermediates = chain[..chain.len() - 1].to_vec();
        verify_x509_chain(leaf, &intermediates, &[root], now_unix)?;
        return Ok(());
    }
    let intermediates: Vec<X509Certificate> = chain
        .iter()
        .filter(|certificate| !roots.iter().any(|root| root.der == certificate.der))
        .cloned()
        .collect();
    verify_x509_chain(leaf, &intermediates, &roots, now_unix)?;
    Ok(())
}

fn record_leaf_certificate(record: &PublisherRecord) -> Result<X509Certificate> {
    let der = record
        .certificate_der
        .as_deref()
        .ok_or_else(|| invalid("x509 publisher record missing certificate"))?;
    let leaf = parse_x509_der(der)?;
    if leaf.fingerprint != record.fingerprint
        || record.spki_fingerprint.as_deref() != Some(leaf.spki_fingerprint.as_str())
    {
        return Err(invalid("x509 publisher certificate fingerprint mismatch"));
    }
    Ok(leaf)
}

fn validate_publisher_record(record: &PublisherRecord, reference: &str) -> Result<()> {
    validate_publisher_reference(reference)?;
    let expected_reference = publisher_reference(&record.publisher_id, &record.key_id)?;
    if expected_reference != reference {
        return Err(invalid("publisher record reference mismatch"));
    }
    if record.display_name.is_empty()
        || record.display_name.len() > 256
        || record.approval.approved_by.is_empty()
        || record.approval.approved_by.len() > 256
        || record.revision == 0
        || record.valid_from > record.expires_at
    {
        return Err(invalid("invalid publisher record"));
    }
    match record.cert_kind {
        PublisherCertKind::Ed25519 => {
            if record.certificate_der.is_some()
                || !record.certificate_chain_der.is_empty()
                || record.spki_fingerprint.is_some()
                || record.fingerprint != fingerprint(&record.public_key)
            {
                return Err(invalid("invalid Ed25519 publisher record"));
            }
        }
        PublisherCertKind::X509CodeSigning => {
            let der = record
                .certificate_der
                .as_deref()
                .ok_or_else(|| invalid("x509 publisher record missing certificate"))?;
            let certificate = parse_x509_der(der)?;
            if certificate.fingerprint != record.fingerprint
                || record.spki_fingerprint.as_deref() != Some(certificate.spki_fingerprint.as_str())
                || !certificate.has_code_signing_eku()
            {
                return Err(invalid("invalid x509 publisher certificate record"));
            }
            if record.subject.as_deref() != Some(certificate.subject.as_str())
                || record.issuer.as_deref() != Some(certificate.issuer.as_str())
                || record.serial.as_deref() != Some(certificate.serial.as_str())
                || !record.eku.iter().any(|oid| oid == OID_EKU_CODE_SIGNING)
            {
                return Err(invalid("invalid x509 publisher certificate metadata"));
            }
            if record.certificate_chain_der.len() > 8 {
                return Err(invalid("x509 certificate chain exceeds maximum depth"));
            }
            for chain_der in &record.certificate_chain_der {
                parse_x509_der(chain_der)?;
            }
        }
    }
    validate_scope(&record.scope)?;
    Ok(())
}

fn validate_policy_record(record: &InsecurePolicyRecord, reference: &str) -> Result<()> {
    validate_insecure_policy_reference(reference)?;
    if insecure_policy_reference(&record.service_id)? != reference
        || record.actor.is_empty()
        || record.actor.len() > 256
        || record.reason.is_empty()
        || record.reason.len() > 4096
        || record.revision == 0
    {
        return Err(invalid("invalid insecure policy record"));
    }
    Ok(())
}

fn write_json_atomic(path: &Path, value: &impl Serialize) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| invalid("invalid trust store path"))?;
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(&serde_json::to_vec_pretty(value)?)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn read_bounded(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_RECORD_BYTES {
                return Err(invalid("invalid trust store record file"));
            }
            let mut bytes = Vec::new();
            File::open(path)?
                .take(MAX_RECORD_BYTES + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX_RECORD_BYTES {
                return Err(invalid("trust store record exceeds bounds"));
            }
            Ok(Some(bytes))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub struct PublisherTrustStore {
    root: Option<PathBuf>,
    publisher_key: [u8; 32],
    policy_key: [u8; 32],
    receipt_key: [u8; 32],
    high_water: BTreeMap<String, u64>,
    records: BTreeMap<String, PublisherEnvelope>,
    policies: BTreeMap<String, PolicyEnvelope>,
    audit: Vec<TrustAuditEvent>,
    audit_log: Option<PathBuf>,
    audit_sequence: u64,
    audit_previous_hash: Option<String>,
    audit_chain_id: String,
}

impl PublisherTrustStore {
    pub fn in_memory(master_key: [u8; 32]) -> Self {
        Self::in_memory_with_builtin(
            master_key,
            BUILT_IN_PUBLISHER_KEY_ID,
            BUILT_IN_PUBLISHER_PUBLIC_KEY,
        )
    }

    pub fn in_memory_with_builtin(
        master_key: [u8; 32],
        builtin_key_id: &str,
        builtin_public_key: [u8; 32],
    ) -> Self {
        let mut store = Self {
            root: None,
            publisher_key: derive_key(&master_key, PUBLISHER_HMAC_DOMAIN),
            policy_key: derive_key(&master_key, POLICY_HMAC_DOMAIN),
            receipt_key: derive_key(&master_key, RECEIPT_HMAC_DOMAIN),
            high_water: BTreeMap::new(),
            records: BTreeMap::new(),
            policies: BTreeMap::new(),
            audit: Vec::new(),
            audit_log: None,
            audit_sequence: 0,
            audit_previous_hash: None,
            audit_chain_id: AUDIT_CHAIN_ID.into(),
        };
        store
            .initialize_builtin(builtin_key_id, builtin_public_key)
            .expect("in-memory built-in publisher initialization");
        store
    }

    pub fn new(root: &Path, master_key: [u8; 32]) -> Result<Self> {
        Self::open(root, master_key)
    }

    pub fn open(root: &Path, master_key: [u8; 32]) -> Result<Self> {
        Self::open_with_builtin(
            root,
            master_key,
            BUILT_IN_PUBLISHER_KEY_ID,
            BUILT_IN_PUBLISHER_PUBLIC_KEY,
        )
    }

    pub fn open_with_builtin(
        root: &Path,
        master_key: [u8; 32],
        builtin_key_id: &str,
        builtin_public_key: [u8; 32],
    ) -> Result<Self> {
        fs::create_dir_all(root)?;
        let root = fs::canonicalize(root)?;
        fs::create_dir_all(root.join("trust/publishers"))?;
        fs::create_dir_all(root.join("trust/policies/insecure"))?;
        let high_water_path = root.join("trust/revisions.json");
        let high_water: BTreeMap<String, u64> = match read_bounded(&high_water_path)? {
            Some(bytes) => serde_json::from_slice(&bytes)?,
            None => BTreeMap::new(),
        };
        let audit_log = root.join("trust/audit.jsonl");
        let (audit_sequence, audit_previous_hash, audit_chain_id) = load_audit_tail(&audit_log)?;
        let mut store = Self {
            root: Some(root),
            publisher_key: derive_key(&master_key, PUBLISHER_HMAC_DOMAIN),
            policy_key: derive_key(&master_key, POLICY_HMAC_DOMAIN),
            receipt_key: derive_key(&master_key, RECEIPT_HMAC_DOMAIN),
            high_water,
            records: BTreeMap::new(),
            policies: BTreeMap::new(),
            audit: Vec::new(),
            audit_log: Some(audit_log),
            audit_sequence,
            audit_previous_hash,
            audit_chain_id,
        };
        store.initialize_builtin(builtin_key_id, builtin_public_key)?;
        Ok(store)
    }

    fn initialize_builtin(&mut self, key_id: &str, public_key: [u8; 32]) -> Result<()> {
        let reference = publisher_reference(BUILT_IN_PUBLISHER_ID, key_id)?;
        if self.get_publisher_by_reference(&reference)?.is_some() {
            return Ok(());
        }
        let mut record = PublisherRecord {
            publisher_id: BUILT_IN_PUBLISHER_ID.into(),
            display_name: BUILT_IN_PUBLISHER_DISPLAY_NAME.into(),
            key_id: key_id.into(),
            public_key,
            fingerprint: fingerprint(&public_key),
            scope: PublisherScope {
                repositories: vec!["service-lasso/*".into()],
                service_ids: vec!["*".into()],
            },
            valid_from: BUILT_IN_VALID_FROM,
            expires_at: BUILT_IN_EXPIRES_AT,
            status: PublisherStatus::Active,
            approval: PublisherApproval {
                approved_at: BUILT_IN_VALID_FROM,
                approved_by: BUILT_IN_PUBLISHER_DISPLAY_NAME.into(),
                approval_method: ApprovalMethod::BuiltIn,
            },
            rotated_from_key_id: None,
            revision: 0,
            cert_kind: PublisherCertKind::Ed25519,
            certificate_der: None,
            certificate_chain_der: Vec::new(),
            subject: None,
            issuer: None,
            serial: None,
            eku: Vec::new(),
            spki_fingerprint: None,
            rotated_from_fingerprint: None,
        };
        let _ = self.store_publisher_record(&mut record)?;
        Ok(())
    }

    fn persist_high_water(&self) -> Result<()> {
        if let Some(root) = &self.root {
            write_json_atomic(&root.join("trust/revisions.json"), &self.high_water)?;
        }
        Ok(())
    }

    fn next_revision(&mut self, reference: &str) -> u64 {
        let _ = self;
        self.high_water
            .get(reference)
            .copied()
            .unwrap_or(0)
            .saturating_add(1)
    }

    fn store_publisher_record(&mut self, record: &mut PublisherRecord) -> Result<PublisherRecord> {
        let reference = publisher_reference(&record.publisher_id, &record.key_id)?;
        let revision = self.next_revision(&reference);
        record.revision = revision;
        validate_publisher_record(record, &reference)?;
        let message = publisher_integrity_message(&reference, revision, record)?;
        let envelope = PublisherEnvelope {
            reference: reference.clone(),
            revision,
            record: record.clone(),
            integrity: hmac_sign(&self.publisher_key, &message),
        };
        if let Some(root) = &self.root {
            let path = root
                .join("trust")
                .join("publishers")
                .join(&record.publisher_id)
                .join(format!("{}.json", record.key_id));
            write_json_atomic(&path, &envelope)?;
        }
        self.records.insert(reference.clone(), envelope);
        self.high_water.insert(reference, revision);
        self.persist_high_water()?;
        Ok(record.clone())
    }

    fn store_policy_record(
        &mut self,
        record: &mut InsecurePolicyRecord,
    ) -> Result<InsecurePolicyRecord> {
        let reference = insecure_policy_reference(&record.service_id)?;
        let revision = self.next_revision(&reference);
        record.revision = revision;
        validate_policy_record(record, &reference)?;
        let message = policy_integrity_message(&reference, revision, record)?;
        let envelope = PolicyEnvelope {
            reference: reference.clone(),
            revision,
            record: record.clone(),
            integrity: hmac_sign(&self.policy_key, &message),
        };
        if let Some(root) = &self.root {
            let path = root
                .join("trust")
                .join("policies")
                .join("insecure")
                .join(format!("{}.json", record.service_id));
            write_json_atomic(&path, &envelope)?;
        }
        self.policies.insert(reference.clone(), envelope);
        self.high_water.insert(reference, revision);
        self.persist_high_water()?;
        Ok(record.clone())
    }

    fn read_publisher_envelope(
        &self,
        publisher_id: &str,
        key_id: &str,
    ) -> Result<Option<PublisherEnvelope>> {
        let reference = publisher_reference(publisher_id, key_id)?;
        validate_publisher_reference(&reference)?;
        let envelope = if let Some(root) = &self.root {
            let path = root
                .join("trust")
                .join("publishers")
                .join(publisher_id)
                .join(format!("{key_id}.json"));
            match read_bounded(&path)? {
                Some(bytes) => Some(serde_json::from_slice::<PublisherEnvelope>(&bytes)?),
                None => None,
            }
        } else {
            self.records.get(&reference).cloned()
        };
        let Some(envelope) = envelope else {
            return Ok(None);
        };
        if envelope.reference != reference || envelope.revision != envelope.record.revision {
            return Err(invalid("publisher record reference or revision mismatch"));
        }
        validate_publisher_record(&envelope.record, &reference)?;
        if envelope.record.publisher_id != publisher_id || envelope.record.key_id != key_id {
            return Err(invalid("publisher record identity mismatch"));
        }
        let message = publisher_integrity_message(&reference, envelope.revision, &envelope.record)?;
        hmac_verify(&self.publisher_key, &message, &envelope.integrity)?;
        if self
            .high_water
            .get(&reference)
            .is_some_and(|high| envelope.revision < *high)
        {
            return Err(invalid("publisher trust record rollback detected"));
        }
        Ok(Some(envelope))
    }

    fn read_policy_envelope(&self, service_id: &str) -> Result<Option<PolicyEnvelope>> {
        let reference = insecure_policy_reference(service_id)?;
        validate_insecure_policy_reference(&reference)?;
        let envelope = if let Some(root) = &self.root {
            let path = root
                .join("trust")
                .join("policies")
                .join("insecure")
                .join(format!("{service_id}.json"));
            match read_bounded(&path)? {
                Some(bytes) => Some(serde_json::from_slice::<PolicyEnvelope>(&bytes)?),
                None => None,
            }
        } else {
            self.policies.get(&reference).cloned()
        };
        let Some(envelope) = envelope else {
            return Ok(None);
        };
        if envelope.reference != reference || envelope.revision != envelope.record.revision {
            return Err(invalid(
                "insecure policy record reference or revision mismatch",
            ));
        }
        validate_policy_record(&envelope.record, &reference)?;
        if envelope.record.service_id != service_id {
            return Err(invalid("insecure policy record identity mismatch"));
        }
        let message = policy_integrity_message(&reference, envelope.revision, &envelope.record)?;
        hmac_verify(&self.policy_key, &message, &envelope.integrity)?;
        if self
            .high_water
            .get(&reference)
            .is_some_and(|high| envelope.revision < *high)
        {
            return Err(invalid("insecure policy record rollback detected"));
        }
        Ok(Some(envelope))
    }

    pub fn get_publisher(
        &self,
        publisher_id: &str,
        key_id: &str,
    ) -> Result<Option<PublisherRecord>> {
        Ok(self
            .read_publisher_envelope(publisher_id, key_id)?
            .map(|envelope| envelope.record))
    }

    pub fn get_publisher_by_reference(&self, reference: &str) -> Result<Option<PublisherRecord>> {
        validate_publisher_reference(reference)?;
        let rest = reference.strip_prefix(PUBLISHER_NAMESPACE_PREFIX).unwrap();
        let (publisher_id, key_id) = rest
            .split_once('/')
            .ok_or_else(|| invalid("invalid publisher reference"))?;
        self.get_publisher(publisher_id, key_id)
    }

    pub fn list_publishers(&self) -> Result<Vec<PublisherRecord>> {
        let mut records = Vec::new();
        if let Some(root) = &self.root {
            let base = root.join("trust/publishers");
            if base.exists() {
                for publisher_entry in fs::read_dir(&base)? {
                    let publisher_entry = publisher_entry?;
                    let meta = fs::symlink_metadata(publisher_entry.path())?;
                    if !meta.is_dir() || meta.file_type().is_symlink() {
                        return Err(invalid("invalid publisher trust directory"));
                    }
                    let publisher_id = publisher_entry
                        .file_name()
                        .to_str()
                        .ok_or_else(|| invalid("invalid publisher identifier"))?
                        .to_owned();
                    for key_entry in fs::read_dir(publisher_entry.path())? {
                        let key_entry = key_entry?;
                        let key_path = key_entry.path();
                        let meta = fs::symlink_metadata(&key_path)?;
                        if !meta.is_file() || meta.file_type().is_symlink() {
                            return Err(invalid("invalid publisher trust entry"));
                        }
                        let file_name = key_entry
                            .file_name()
                            .to_str()
                            .ok_or_else(|| invalid("invalid publisher key file"))?
                            .to_owned();
                        let key_id = file_name
                            .strip_suffix(".json")
                            .ok_or_else(|| invalid("invalid publisher key file"))?;
                        if let Some(record) = self.get_publisher(&publisher_id, key_id)? {
                            records.push(record);
                        }
                    }
                }
            }
        } else {
            for reference in self.records.keys() {
                if let Some(record) = self.get_publisher_by_reference(reference)? {
                    records.push(record);
                }
            }
        }
        records.sort_by(|a, b| (&a.publisher_id, &a.key_id).cmp(&(&b.publisher_id, &b.key_id)));
        Ok(records)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_publisher_record(
        &mut self,
        publisher_id: &str,
        display_name: &str,
        key_id: &str,
        public_key: [u8; 32],
        scope: PublisherScope,
        valid_from: u64,
        expires_at: u64,
        approved_by: &str,
        approval_method: ApprovalMethod,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        let reference = publisher_reference(publisher_id, key_id)?;
        if display_name.trim().is_empty() || approved_by.trim().is_empty() {
            return Err(invalid(
                "publisher approval requires actor and display name",
            ));
        }
        validate_scope(&scope)?;
        if valid_from > expires_at {
            return Err(invalid("invalid publisher validity window"));
        }
        if public_key == [0u8; 32] {
            return Err(invalid("invalid Ed25519 public key"));
        }
        let mut record = PublisherRecord {
            publisher_id: publisher_id.into(),
            display_name: display_name.into(),
            key_id: key_id.into(),
            public_key,
            fingerprint: fingerprint(&public_key),
            scope,
            valid_from,
            expires_at,
            status: PublisherStatus::Active,
            approval: PublisherApproval {
                approved_at: now_unix,
                approved_by: approved_by.into(),
                approval_method,
            },
            rotated_from_key_id: None,
            revision: 0,
            cert_kind: PublisherCertKind::Ed25519,
            certificate_der: None,
            certificate_chain_der: Vec::new(),
            subject: None,
            issuer: None,
            serial: None,
            eku: Vec::new(),
            spki_fingerprint: None,
            rotated_from_fingerprint: None,
        };
        let result = self.store_publisher_record(&mut record)?;
        let mut metadata = BTreeMap::new();
        metadata.insert("publisherid".into(), Value::String(publisher_id.into()));
        metadata.insert("keyid".into(), Value::String(key_id.into()));
        metadata.insert("reference".into(), Value::String(reference));
        metadata.insert("revision".into(), Value::from(result.revision));
        self.audit_event(
            "trust.publisher.approved",
            "success",
            &format!("Publisher key approved: {publisher_id}/{key_id}"),
            None,
            approved_by,
            None,
            metadata,
            now_unix,
        );
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn approve_by_fingerprint(
        &mut self,
        publisher_id: &str,
        display_name: &str,
        key_id: &str,
        public_key: &[u8],
        supplied_fingerprint: &str,
        scope: PublisherScope,
        valid_from: u64,
        expires_at: u64,
        approved_by: &str,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        let key: [u8; 32] = public_key
            .try_into()
            .map_err(|_| invalid("Ed25519 public key must be 32 bytes"))?;
        let expected = fingerprint(&key);
        let supplied = supplied_fingerprint.to_ascii_lowercase();
        if supplied.len() != 64
            || !supplied.bytes().all(|b| b.is_ascii_hexdigit())
            || supplied != expected
        {
            self.audit_event(
                "trust.publisher.approval.denied",
                "failure",
                "Publisher fingerprint confirmation rejected",
                Some("fingerprint mismatch"),
                approved_by,
                None,
                BTreeMap::new(),
                now_unix,
            );
            return Err(invalid("publisher fingerprint does not match public key"));
        }
        self.add_publisher_record(
            publisher_id,
            display_name,
            key_id,
            key,
            scope,
            valid_from,
            expires_at,
            approved_by,
            ApprovalMethod::FingerprintConfirmed,
            now_unix,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn import_publisher_key(
        &mut self,
        publisher_id: &str,
        display_name: &str,
        key_id: &str,
        key_material: &str,
        scope: PublisherScope,
        valid_from: u64,
        expires_at: u64,
        approved_by: &str,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        if key_material.contains("-----BEGIN CERTIFICATE-----") {
            return self.import_publisher_certificate(
                publisher_id,
                display_name,
                key_id,
                key_material,
                scope,
                valid_from,
                expires_at,
                approved_by,
                now_unix,
            );
        }
        let key = parse_public_key_material(key_material)?;
        let record = self.add_publisher_record(
            publisher_id,
            display_name,
            key_id,
            key,
            scope,
            valid_from,
            expires_at,
            approved_by,
            ApprovalMethod::ImportedCert,
            now_unix,
        )?;
        let mut metadata = BTreeMap::new();
        metadata.insert("publisherid".into(), Value::String(publisher_id.into()));
        metadata.insert("keyid".into(), Value::String(key_id.into()));
        self.audit_event(
            "trust.publisher.imported",
            "success",
            &format!("Publisher certificate imported: {publisher_id}/{key_id}"),
            None,
            approved_by,
            None,
            metadata,
            now_unix,
        );
        Ok(record)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn import_publisher_certificate(
        &mut self,
        publisher_id: &str,
        display_name: &str,
        key_id: &str,
        certificate_material: &str,
        scope: PublisherScope,
        valid_from: u64,
        expires_at: u64,
        approved_by: &str,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        self.import_publisher_certificate_bytes(
            publisher_id,
            display_name,
            key_id,
            certificate_material.as_bytes(),
            scope,
            valid_from,
            expires_at,
            approved_by,
            ApprovalMethod::ImportedCert,
            None,
            now_unix,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn import_publisher_certificate_der(
        &mut self,
        publisher_id: &str,
        display_name: &str,
        key_id: &str,
        certificate_der: &[u8],
        scope: PublisherScope,
        valid_from: u64,
        expires_at: u64,
        approved_by: &str,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        self.import_publisher_certificate_bytes(
            publisher_id,
            display_name,
            key_id,
            certificate_der,
            scope,
            valid_from,
            expires_at,
            approved_by,
            ApprovalMethod::ImportedCert,
            None,
            now_unix,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn import_x509_certificate(
        &mut self,
        publisher_id: &str,
        display_name: &str,
        key_id: &str,
        certificate_material: &str,
        scope: PublisherScope,
        valid_from: u64,
        expires_at: u64,
        approved_by: &str,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        self.import_publisher_certificate(
            publisher_id,
            display_name,
            key_id,
            certificate_material,
            scope,
            valid_from,
            expires_at,
            approved_by,
            now_unix,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn approve_publisher_certificate(
        &mut self,
        publisher_id: &str,
        display_name: &str,
        key_id: &str,
        certificate_material: &str,
        scope: PublisherScope,
        valid_from: u64,
        expires_at: u64,
        approved_by: &str,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        self.import_publisher_certificate(
            publisher_id,
            display_name,
            key_id,
            certificate_material,
            scope,
            valid_from,
            expires_at,
            approved_by,
            now_unix,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn approve_x509_by_fingerprint(
        &mut self,
        publisher_id: &str,
        display_name: &str,
        key_id: &str,
        certificate_material: &str,
        supplied_fingerprint: &str,
        scope: PublisherScope,
        valid_from: u64,
        expires_at: u64,
        approved_by: &str,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        let certificates = parse_certificate_bundle(certificate_material.as_bytes())?;
        let leaf = select_leaf_certificate(&certificates)?;
        let expected = leaf.fingerprint.to_ascii_lowercase();
        let supplied = supplied_fingerprint.to_ascii_lowercase();
        if supplied.len() != 64
            || !supplied.bytes().all(|b| b.is_ascii_hexdigit())
            || supplied != expected
        {
            self.audit_event(
                "trust.publisher.approval.denied",
                "failure",
                "Publisher certificate fingerprint confirmation rejected",
                Some("fingerprint mismatch"),
                approved_by,
                None,
                BTreeMap::new(),
                now_unix,
            );
            return Err(invalid("publisher fingerprint does not match certificate"));
        }
        self.import_publisher_certificate_bytes(
            publisher_id,
            display_name,
            key_id,
            certificate_material.as_bytes(),
            scope,
            valid_from,
            expires_at,
            approved_by,
            ApprovalMethod::FingerprintConfirmed,
            None,
            now_unix,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rotate_publisher_certificate(
        &mut self,
        publisher_id: &str,
        display_name: &str,
        key_id: &str,
        certificate_material: &str,
        scope: PublisherScope,
        valid_from: u64,
        expires_at: u64,
        approved_by: &str,
        rotated_from_fingerprint: &str,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        let previous = self
            .list_publishers()?
            .into_iter()
            .find(|record| {
                record.publisher_id == publisher_id
                    && record.fingerprint == rotated_from_fingerprint.to_ascii_lowercase()
            })
            .ok_or_else(|| invalid("rotation source certificate is not approved"))?;
        self.import_publisher_certificate_bytes(
            publisher_id,
            display_name,
            key_id,
            certificate_material.as_bytes(),
            scope,
            valid_from,
            expires_at,
            approved_by,
            ApprovalMethod::FingerprintConfirmed,
            Some((previous.fingerprint, previous.key_id)),
            now_unix,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn import_publisher_certificate_bytes(
        &mut self,
        publisher_id: &str,
        display_name: &str,
        key_id: &str,
        certificate_material: &[u8],
        scope: PublisherScope,
        valid_from: u64,
        expires_at: u64,
        approved_by: &str,
        approval_method: ApprovalMethod,
        rotation: Option<(String, String)>,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        let reference = publisher_reference(publisher_id, key_id)?;
        if display_name.trim().is_empty() || approved_by.trim().is_empty() {
            return Err(invalid(
                "publisher approval requires actor and display name",
            ));
        }
        validate_scope(&scope)?;
        if valid_from > expires_at {
            return Err(invalid("invalid publisher validity window"));
        }
        let certificates = parse_certificate_bundle(certificate_material)?;
        let leaf = select_leaf_certificate(&certificates)?;
        if !leaf.has_code_signing_eku() {
            return Err(invalid(
                "leaf certificate missing codeSigning extended key usage",
            ));
        }
        if !leaf.is_valid_at(now_unix) {
            return Err(invalid("leaf certificate is expired or not yet valid"));
        }
        let chain = build_chain_bundle(&certificates, leaf)?;
        let chain_certs = parse_chain_certificates(&chain)?;
        verify_chain_for_record(leaf, &chain_certs, now_unix)?;
        let (rotated_from_key_id, rotated_from_fingerprint) = match rotation {
            Some((fingerprint, key_id)) => (Some(key_id), Some(fingerprint)),
            None => (None, None),
        };
        let mut record = PublisherRecord {
            publisher_id: publisher_id.into(),
            display_name: display_name.into(),
            key_id: key_id.into(),
            public_key: [0u8; 32],
            fingerprint: leaf.fingerprint.clone(),
            scope,
            valid_from,
            expires_at,
            status: PublisherStatus::Active,
            approval: PublisherApproval {
                approved_at: now_unix,
                approved_by: approved_by.into(),
                approval_method,
            },
            rotated_from_key_id,
            revision: 0,
            cert_kind: PublisherCertKind::X509CodeSigning,
            certificate_der: Some(leaf.der.clone()),
            certificate_chain_der: chain,
            subject: Some(leaf.subject.clone()),
            issuer: Some(leaf.issuer.clone()),
            serial: Some(leaf.serial.clone()),
            eku: leaf.eku.clone(),
            spki_fingerprint: Some(leaf.spki_fingerprint.clone()),
            rotated_from_fingerprint,
        };
        let result = self.store_publisher_record(&mut record)?;
        let mut metadata = BTreeMap::new();
        metadata.insert("publisherid".into(), Value::String(publisher_id.into()));
        metadata.insert("keyid".into(), Value::String(key_id.into()));
        metadata.insert("reference".into(), Value::String(reference));
        metadata.insert("certkind".into(), Value::String("x509_code_signing".into()));
        metadata.insert(
            "fingerprint".into(),
            Value::String(result.fingerprint.clone()),
        );
        metadata.insert("revision".into(), Value::from(result.revision));
        self.audit_event(
            "trust.publisher.approved",
            "success",
            &format!("Publisher X.509 certificate approved: {publisher_id}/{key_id}"),
            None,
            approved_by,
            None,
            metadata,
            now_unix,
        );
        Ok(result)
    }

    pub fn set_publisher_status(
        &mut self,
        publisher_id: &str,
        key_id: &str,
        status: PublisherStatus,
        actor: &str,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        if actor.trim().is_empty() {
            return Err(invalid("publisher status change requires actor"));
        }
        let mut record = self
            .get_publisher(publisher_id, key_id)?
            .ok_or_else(|| invalid("unknown publisher key"))?;
        record.status = status;
        let result = self.store_publisher_record(&mut record)?;
        let action = format!("trust.publisher.{}", status.as_str());
        let mut metadata = BTreeMap::new();
        metadata.insert("publisherid".into(), Value::String(publisher_id.into()));
        metadata.insert("keyid".into(), Value::String(key_id.into()));
        metadata.insert("status".into(), Value::String(status.as_str().into()));
        metadata.insert("revision".into(), Value::from(result.revision));
        self.audit_event(
            &action,
            "success",
            &format!(
                "Publisher {publisher_id}/{key_id} marked {}",
                status.as_str()
            ),
            None,
            actor,
            None,
            metadata,
            now_unix,
        );
        Ok(result)
    }

    pub fn set_publisher_id_status(
        &mut self,
        publisher_id: &str,
        status: PublisherStatus,
        actor: &str,
        now_unix: u64,
    ) -> Result<Vec<PublisherRecord>> {
        let keys: Vec<String> = self
            .list_publishers()?
            .into_iter()
            .filter(|record| record.publisher_id == publisher_id)
            .map(|record| record.key_id)
            .collect();
        if keys.is_empty() {
            return Err(invalid("unknown publisher"));
        }
        let mut updated = Vec::new();
        for key_id in keys {
            updated.push(self.set_publisher_status(
                publisher_id,
                &key_id,
                status,
                actor,
                now_unix,
            )?);
        }
        Ok(updated)
    }

    pub fn rotate_publisher_key(
        &mut self,
        statement: &KeyRotationStatement,
        operator_approved: bool,
        approved_by: &str,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        validate_publisher_reference(&publisher_reference(
            &statement.publisher_id,
            &statement.new_key_id,
        )?)?;
        if statement.old_key_id == statement.new_key_id {
            return Err(invalid("rotation must select a new key"));
        }
        let old = self
            .get_publisher(&statement.publisher_id, &statement.old_key_id)?
            .ok_or_else(|| invalid("unknown current publisher key"))?;
        if statement.valid_from > statement.expires_at || statement.new_public_key == [0u8; 32] {
            return Err(invalid("invalid key rotation statement"));
        }
        validate_scope(&statement.scope)?;
        let signed = statement.verify_signature(&old.public_key).is_ok();
        if signed && (!old.is_active() || !old.is_valid_at(now_unix)) {
            return Err(invalid("current publisher key cannot authorize rotation"));
        }
        if !signed && !operator_approved {
            self.audit_event(
                "trust.publisher.rotation.denied",
                "failure",
                "Publisher key rotation rejected",
                Some("signature invalid and not operator approved"),
                if approved_by.is_empty() {
                    "system"
                } else {
                    approved_by
                },
                None,
                BTreeMap::new(),
                now_unix,
            );
            return Err(invalid(
                "key rotation requires old-key signature or operator approval",
            ));
        }
        if operator_approved && approved_by.trim().is_empty() {
            return Err(invalid("operator-approved rotation requires actor"));
        }
        if let Some(existing) =
            self.get_publisher(&statement.publisher_id, &statement.new_key_id)?
        {
            if existing.public_key != statement.new_public_key {
                return Err(invalid("rotation key differs from stored publisher key"));
            }
            if existing.rotated_from_key_id.as_deref() != Some(statement.old_key_id.as_str()) {
                return Err(invalid("rotation key is not chained to current key"));
            }
        }
        let approver = if operator_approved {
            approved_by.to_owned()
        } else {
            format!("key-rotation:{}", statement.old_key_id)
        };
        let approval_method = if operator_approved {
            ApprovalMethod::FingerprintConfirmed
        } else {
            old.approval.approval_method
        };
        let mut record = PublisherRecord {
            publisher_id: statement.publisher_id.clone(),
            display_name: old.display_name.clone(),
            key_id: statement.new_key_id.clone(),
            public_key: statement.new_public_key,
            fingerprint: fingerprint(&statement.new_public_key),
            scope: statement.scope.clone(),
            valid_from: statement.valid_from,
            expires_at: statement.expires_at,
            status: PublisherStatus::Active,
            approval: PublisherApproval {
                approved_at: now_unix,
                approved_by: approver.clone(),
                approval_method,
            },
            rotated_from_key_id: Some(statement.old_key_id.clone()),
            revision: 0,
            cert_kind: PublisherCertKind::Ed25519,
            certificate_der: None,
            certificate_chain_der: Vec::new(),
            subject: None,
            issuer: None,
            serial: None,
            eku: Vec::new(),
            spki_fingerprint: None,
            rotated_from_fingerprint: None,
        };
        let result = self.store_publisher_record(&mut record)?;
        let mut metadata = BTreeMap::new();
        metadata.insert(
            "publisherid".into(),
            Value::String(statement.publisher_id.clone()),
        );
        metadata.insert(
            "oldkeyid".into(),
            Value::String(statement.old_key_id.clone()),
        );
        metadata.insert(
            "newkeyid".into(),
            Value::String(statement.new_key_id.clone()),
        );
        metadata.insert(
            "method".into(),
            Value::String(if operator_approved {
                "operator".into()
            } else {
                "old_key".into()
            }),
        );
        metadata.insert("revision".into(), Value::from(result.revision));
        self.audit_event(
            "trust.publisher.key.rotated",
            "success",
            &format!(
                "Publisher key rotated: {}/{} -> {}",
                statement.publisher_id, statement.old_key_id, statement.new_key_id
            ),
            None,
            &approver,
            None,
            metadata,
            now_unix,
        );
        Ok(result)
    }

    pub fn verify_key_rotation(
        &mut self,
        current_publisher_id: &str,
        current_key_id: &str,
        next_publisher_id: &str,
        next_key_id: &str,
        rotation: Option<&KeyRotationStatement>,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        if current_publisher_id != next_publisher_id {
            return Err(invalid("publisher swap rejected during key rotation"));
        }
        let current = self
            .get_publisher(current_publisher_id, current_key_id)?
            .ok_or_else(|| invalid("current publisher key missing"))?;
        if !current.is_active() {
            return Err(invalid("current publisher key is disabled or revoked"));
        }
        if !current.is_valid_at(now_unix) {
            return Err(invalid(
                "current publisher key is outside its validity window",
            ));
        }
        let statement =
            rotation.ok_or_else(|| invalid("publisher key change requires rotation statement"))?;
        if statement.publisher_id != current_publisher_id
            || statement.old_key_id != current_key_id
            || statement.new_key_id != next_key_id
        {
            return Err(invalid(
                "key rotation statement does not match pinned publisher",
            ));
        }
        let signed = statement.verify_signature(&current.public_key).is_ok();
        let existing = self.get_publisher(next_publisher_id, next_key_id)?;
        let mut record = match existing {
            Some(record) => {
                if record.public_key != statement.new_public_key
                    || record.rotated_from_key_id.as_deref() != Some(current_key_id)
                {
                    return Err(invalid("key rotation does not match stored publisher key"));
                }
                if !signed && !record.is_active() {
                    return Err(invalid("operator-approved rotation key is not active"));
                }
                record
            }
            None => {
                if !signed {
                    return Err(invalid("key rotation is not operator approved"));
                }
                self.rotate_publisher_key(statement, false, "", now_unix)?
            }
        };
        record = self
            .get_publisher(next_publisher_id, next_key_id)?
            .unwrap_or(record);
        if !record.is_active() {
            return Err(invalid("rotated publisher key is not active"));
        }
        if !record.is_valid_at(now_unix) {
            return Err(invalid("rotated publisher key expired"));
        }
        validate_scope(&record.scope)?;
        Ok(record)
    }

    pub fn set_insecure_policy(
        &mut self,
        service_id: &str,
        allow_insecure_execution: bool,
        allow_insecure_updates: bool,
        actor: &str,
        reason: &str,
        now_unix: u64,
    ) -> Result<InsecurePolicyRecord> {
        let reference = insecure_policy_reference(service_id)?;
        validate_insecure_policy_reference(&reference)?;
        if actor.trim().is_empty() || reason.trim().is_empty() {
            return Err(invalid("insecure policy change requires actor and reason"));
        }
        let mut record = InsecurePolicyRecord {
            service_id: service_id.into(),
            allow_insecure_execution,
            allow_insecure_updates,
            actor: actor.into(),
            timestamp: now_unix,
            reason: reason.into(),
            revision: 0,
        };
        let result = self.store_policy_record(&mut record)?;
        let mut metadata = BTreeMap::new();
        metadata.insert("serviceid".into(), Value::String(service_id.into()));
        metadata.insert("execution".into(), Value::Bool(allow_insecure_execution));
        metadata.insert("updates".into(), Value::Bool(allow_insecure_updates));
        metadata.insert("revision".into(), Value::from(result.revision));
        let action = if allow_insecure_execution || allow_insecure_updates {
            "service.insecure.policy.enabled"
        } else {
            "service.insecure.policy.disabled"
        };
        self.audit_event(
            action,
            "success",
            &format!("Insecure policy updated for {service_id}"),
            Some(reason),
            actor,
            Some(service_id),
            metadata,
            now_unix,
        );
        Ok(result)
    }

    pub fn get_insecure_policy(&self, service_id: &str) -> Result<Option<InsecurePolicyRecord>> {
        Ok(self
            .read_policy_envelope(service_id)?
            .map(|envelope| envelope.record))
    }

    pub fn insecure_warning_status(
        &self,
        service_id: &str,
    ) -> Result<Option<InsecureWarningStatus>> {
        Ok(self
            .get_insecure_policy(service_id)?
            .map(|record| InsecureWarningStatus {
                service_id: record.service_id,
                allow_insecure_execution: record.allow_insecure_execution,
                allow_insecure_updates: record.allow_insecure_updates,
                warning: record.allow_insecure_execution || record.allow_insecure_updates,
                actor: record.actor,
                timestamp: record.timestamp,
                reason: record.reason,
                revision: record.revision,
            }))
    }

    pub(crate) fn seal_install_receipt(&self, receipt: &mut TrustedInstallReceipt) -> Result<()> {
        let message = receipt_integrity_message(receipt)?;
        receipt.integrity = hmac_sign(&self.receipt_key, &message);
        Ok(())
    }

    pub fn verify_install_receipt(&self, receipt: &TrustedInstallReceipt) -> Result<()> {
        let message = receipt_integrity_message(receipt)?;
        hmac_verify(&self.receipt_key, &message, &receipt.integrity)?;
        let expected_payload_digest = {
            let mut hasher = Sha256::new();
            hasher.update(canonical_json(&receipt.files)?);
            format!("{:x}", hasher.finalize())
        };
        if receipt.payload_digest != expected_payload_digest {
            return Err(invalid("install receipt payload digest mismatch"));
        }
        if pin(&receipt.sha256)? != receipt.sha256 {
            return Err(invalid("invalid install receipt sha256"));
        }
        Ok(())
    }

    fn validate_release_inner(
        &self,
        signed: &SignedReleaseManifest,
        selection: &Selection,
        now_unix: u64,
    ) -> Result<PublisherRecord> {
        let manifest = &signed.manifest;
        if manifest.service_id.trim().is_empty()
            || manifest.version.trim().is_empty()
            || manifest.version.len() > 128
            || manifest.asset.trim().is_empty()
            || manifest.asset.len() > 256
            || manifest.sequence == 0
        {
            return Err(invalid("invalid release manifest"));
        }
        pin(&manifest.sha256)?;
        let (owner, repository) = manifest
            .repository
            .split_once('/')
            .ok_or_else(|| invalid("invalid release repository"))?;
        if repository.contains('/')
            || !valid_reference_segment(owner, false)
            || !valid_reference_segment(repository, false)
        {
            return Err(invalid("invalid release repository"));
        }
        validate_publisher_reference(&publisher_reference(&signed.publisher_id, &signed.key_id)?)?;
        if signed.signature.is_empty() {
            return Err(invalid("missing release signature"));
        }
        if manifest.elf_binaries.len() > 65_536 {
            return Err(invalid("release manifest ELF inventory exceeds limits"));
        }
        for (path, digest) in &manifest.elf_binaries {
            validate_elf_manifest_entry(path, digest)?;
        }
        let record = self
            .get_publisher(&signed.publisher_id, &signed.key_id)?
            .ok_or_else(|| invalid("unknown publisher key"))?;
        if !record.is_active() {
            return Err(invalid("publisher key is disabled or revoked"));
        }
        if !record.is_valid_at(now_unix) {
            return Err(invalid("publisher key is outside its validity window"));
        }
        if record.approval.approved_by.trim().is_empty() {
            return Err(invalid("publisher key is not approved"));
        }
        if !record.matches_scope(&manifest.repository, &manifest.service_id) {
            return Err(invalid("release outside publisher scope"));
        }
        match record.cert_kind {
            PublisherCertKind::Ed25519 => {
                if signed.signature.len() != 64 {
                    return Err(invalid("missing release signature"));
                }
                UnparsedPublicKey::new(&ED25519, &record.public_key)
                    .verify(&manifest.payload_bytes()?, &signed.signature)
                    .map_err(|_| invalid("invalid release manifest signature"))?;
            }
            PublisherCertKind::X509CodeSigning => {
                let leaf = record_leaf_certificate(&record)?;
                if !leaf.has_code_signing_eku() {
                    return Err(invalid(
                        "leaf certificate missing codeSigning extended key usage",
                    ));
                }
                if !leaf.is_valid_at(now_unix) {
                    return Err(invalid("leaf certificate is expired or not yet valid"));
                }
                let chain = parse_chain_certificates(&record.certificate_chain_der)?;
                verify_chain_for_record(&leaf, &chain, now_unix)?;
                verify_message_with_certificate(
                    &leaf,
                    &manifest.payload_bytes()?,
                    &signed.signature,
                )
                .map_err(|_| invalid("invalid release manifest signature"))?;
            }
        }
        if manifest.service_id != selection.service_id
            || manifest.version != selection.version
            || manifest.repository != selection.repo
            || manifest.asset != selection.asset_name
        {
            return Err(invalid("release manifest differs from selection"));
        }
        if let Some(selected_sha) = &selection.sha256
            && pin(selected_sha)? != manifest.sha256
        {
            return Err(invalid(
                "release manifest sha256 differs from selection pin",
            ));
        }
        Ok(record)
    }

    pub fn verify_release_manifest(
        &mut self,
        signed: &SignedReleaseManifest,
        selection: &Selection,
        now_unix: u64,
        gate: &str,
    ) -> Result<PublisherRecord> {
        match self.validate_release_inner(signed, selection, now_unix) {
            Ok(record) => {
                let mut metadata = BTreeMap::new();
                metadata.insert("gate".into(), Value::String(gate.into()));
                metadata.insert(
                    "publisherid".into(),
                    Value::String(record.publisher_id.clone()),
                );
                metadata.insert("keyid".into(), Value::String(record.key_id.clone()));
                metadata.insert("sequence".into(), Value::from(signed.manifest.sequence));
                self.audit_event(
                    &format!("trust.{gate}.verified"),
                    "success",
                    &format!("Signed release verified at {gate}"),
                    None,
                    "system",
                    Some(&selection.service_id),
                    metadata,
                    now_unix,
                );
                Ok(record)
            }
            Err(error) => {
                self.record_gate_denial(
                    gate,
                    &selection.service_id,
                    Some(&signed.publisher_id),
                    Some(&signed.key_id),
                    &error.to_string(),
                    now_unix,
                );
                Err(error)
            }
        }
    }

    pub(crate) fn record_gate_denial(
        &mut self,
        gate: &str,
        service_id: &str,
        publisher_id: Option<&str>,
        key_id: Option<&str>,
        reason: &str,
        now_unix: u64,
    ) {
        let mut metadata = BTreeMap::new();
        metadata.insert("gate".into(), Value::String(gate.into()));
        if let Some(publisher_id) = publisher_id {
            metadata.insert("publisherid".into(), Value::String(publisher_id.into()));
        }
        if let Some(key_id) = key_id {
            metadata.insert("keyid".into(), Value::String(key_id.into()));
        }
        self.audit_event(
            &format!("trust.{gate}.denied"),
            "failure",
            &format!("Release denied at {gate}"),
            Some(reason),
            "system",
            Some(service_id),
            metadata,
            now_unix,
        );
    }

    pub(crate) fn record_insecure_event(
        &mut self,
        action: &str,
        service_id: &str,
        reason: &str,
        metadata: BTreeMap<String, Value>,
        now_unix: u64,
    ) {
        self.audit_event(
            action,
            "success",
            &format!("Insecure operation allowed for {service_id}"),
            Some(reason),
            "system",
            Some(service_id),
            metadata,
            now_unix,
        );
    }

    pub fn audit_events(&self) -> &[TrustAuditEvent] {
        &self.audit
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn audit_event(
        &mut self,
        action: &str,
        outcome: &str,
        summary: &str,
        reason: Option<&str>,
        actor: &str,
        service_id: Option<&str>,
        metadata: BTreeMap<String, Value>,
        now_unix: u64,
    ) {
        let sequence = self.audit_sequence.saturating_add(1);
        let id = format!("trust-{now_unix}-{sequence}");
        let timestamp = unix_to_iso(now_unix);
        let mut event = TrustAuditEvent {
            id: id.clone(),
            timestamp,
            timestamp_unix: now_unix,
            source: "Service Lasso".into(),
            action: action.into(),
            actor: if actor.trim().is_empty() {
                "system".into()
            } else {
                actor.into()
            },
            outcome: outcome.into(),
            status_code: if outcome == "success" { 200 } else { 403 },
            summary: summary.into(),
            reason: reason.map(str::to_owned),
            correlation_id: id,
            related_revision_id: metadata
                .get("revision")
                .and_then(Value::as_u64)
                .map(|value| value.to_string()),
            chain_id: self.audit_chain_id.clone(),
            service_id: service_id.map(str::to_owned),
            metadata: if metadata.is_empty() {
                None
            } else {
                Some(metadata)
            },
            sequence,
            previous_hash: self.audit_previous_hash.clone(),
            event_hash: String::new(),
            chain_status: "verified".into(),
        };
        event.event_hash = event_hash(&event);
        self.audit_sequence = sequence;
        self.audit_previous_hash = Some(event.event_hash.clone());
        if let Some(path) = &self.audit_log
            && let Ok(encoded) = serde_json::to_vec(&event)
        {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = file.write_all(&encoded);
                let _ = file.write_all(b"\n");
            }
        }
        self.audit.push(event);
    }
}

fn load_audit_tail(path: &Path) -> Result<(u64, Option<String>, String)> {
    let Some(bytes) = read_bounded(path)? else {
        return Ok((0, None, AUDIT_CHAIN_ID.into()));
    };
    let text = String::from_utf8_lossy(&bytes);
    if let Some(last) = text.lines().rev().find(|line| !line.trim().is_empty())
        && let Ok(value) = serde_json::from_str::<TrustAuditEvent>(last)
    {
        return Ok((
            value.sequence,
            Some(value.event_hash),
            if value.chain_id.is_empty() {
                AUDIT_CHAIN_ID.into()
            } else {
                value.chain_id
            },
        ));
    }
    Ok((0, None, AUDIT_CHAIN_ID.into()))
}

fn event_hash(event: &TrustAuditEvent) -> String {
    let mut value = serde_json::to_value(event).unwrap_or(Value::Null);
    if let Value::Object(map) = &mut value {
        map.remove("eventHash");
        map.remove("chainStatus");
    }
    let mut bytes = Vec::new();
    if write_canonical(&value, &mut bytes).is_err() {
        return String::new();
    }
    format!("{:x}", Sha256::digest(&bytes))
}

fn unix_to_iso(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let day_seconds = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = day_seconds / 3600;
    let minute = (day_seconds % 3600) / 60;
    let second = day_seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.000Z")
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

pub(crate) fn payload_files_digest(files: &BTreeMap<String, String>) -> Result<String> {
    let mut hasher = Sha256::new();
    hasher.update(canonical_json(files)?);
    Ok(format!("{:x}", hasher.finalize()))
}
