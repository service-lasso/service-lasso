//! Additive trust approval, certificate expiry, and publisher revocation API.
//! No private key, path, or raw certificate bytes leave this module.
use crate::{Decision, Effect, Query, Role};
use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

pub const CERTIFICATES: &str = "/api/v1/trust/certificates";
pub const SERVICES: &str = "/api/v1/trust/services";
const TRUST_PREFIX: &str = "/api/v1/trust/";
const MAX_CERT_BYTES: usize = 32 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Certificates,
    Services,
    Approve(String),
    Revoke(String),
    Insecure(String),
    Invalid(&'static str),
}

impl Route {
    fn is_mutation(&self) -> bool {
        matches!(self, Self::Approve(_) | Self::Revoke(_) | Self::Insecure(_))
    }
}

/// Classify a trust route. Invalid IDs still classify as their intended mutation so the
/// caller can return a bounded 400 instead of falling through to an unrelated route.
pub fn route(method: &str, target: &str) -> Option<Route> {
    let path = target.split('?').next()?;
    let query = target.contains('?');
    if path == CERTIFICATES && method == "GET" && !query {
        return Some(Route::Certificates);
    }
    if path == SERVICES && method == "GET" && !query {
        return Some(Route::Services);
    }
    if method == "POST" && !query {
        if let Some(rest) = path.strip_prefix("/api/v1/trust/services/") {
            if let Some(raw) = rest.strip_suffix("/approve") {
                return Some(match decode_id(raw) {
                    Some(id) => Route::Approve(id),
                    None => Route::Invalid("service"),
                });
            }
            if let Some(raw) = rest.strip_suffix("/insecure") {
                return Some(match decode_id(raw) {
                    Some(id) => Route::Insecure(id),
                    None => Route::Invalid("service"),
                });
            }
        }
        if let Some(raw) = path
            .strip_prefix("/api/v1/trust/publishers/")
            .and_then(|r| r.strip_suffix("/revoke"))
        {
            return Some(match decode_id(raw) {
                Some(id) => Route::Revoke(id),
                None => Route::Invalid("publisher"),
            });
        }
    }
    if path.starts_with(TRUST_PREFIX) || path == "/api/v1/trust" {
        return Some(Route::Invalid("route"));
    }
    None
}

pub fn is_certificates(method: &str, target: &str) -> bool {
    route(method, target) == Some(Route::Certificates)
}

fn decode_id(raw: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(raw.len());
    let mut input = raw.bytes();
    while let Some(byte) = input.next() {
        bytes.push(if byte == b'%' {
            let high = char::from(input.next()?).to_digit(16)?;
            let low = char::from(input.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        });
    }
    let value = String::from_utf8(bytes).ok()?;
    (!value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b)))
    .then_some(value)
}

#[derive(Clone, Debug, Default)]
struct ServiceBase {
    id: String,
    publisher_id: Option<String>,
    cert_name: Option<String>,
    cert_display_name: Option<String>,
    key_id: Option<String>,
    fingerprint: Option<String>,
    valid_from_raw: Option<String>,
    expires_at_raw: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    cert_status: Option<String>,
    revoked: bool,
    scope: String,
    explicit_approval: Option<String>,
    approval_method: Option<String>,
    allow_exec: bool,
    allow_updates: bool,
    has_cert: bool,
    insecure_reason: Option<String>,
    cert_kind: Option<String>,
    subject: Option<String>,
    issuer: Option<String>,
    serial: Option<String>,
    spki_fingerprint: Option<String>,
    eku: Vec<String>,
    x509_metadata: bool,
}

#[derive(Clone, Debug)]
struct ServiceProjection {
    base: ServiceBase,
    service_id: String,
    approval_status: String,
    approval_method: Option<String>,
    certified: bool,
    revoked: bool,
    expired: bool,
    disabled: bool,
    cert_expiry_status: Option<&'static str>,
    days_until_expiry: Option<i64>,
    allow_exec: bool,
    allow_updates: bool,
    insecure_reason: Option<String>,
    approved: bool,
}

fn non_empty_str(value: Option<&V>) -> Option<String> {
    value
        .and_then(V::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
        .map(str::to_owned)
}

fn sources(row: &V) -> Vec<&V> {
    vec![
        row,
        &row["trust"],
        &row["publisherCertificate"],
        &row["certificate"],
        &row["publisher"],
        &row["trust"]["certificate"],
        &row["trust"]["publisher"],
        &row["trust"]["publisher"]["certificate"],
        &row["publisher"]["certificate"],
    ]
}

fn trust_sources(row: &V) -> Vec<&V> {
    vec![
        &row["trust"],
        &row["publisherCertificate"],
        &row["certificate"],
        &row["publisher"],
        &row["trust"]["certificate"],
        &row["trust"]["publisher"],
        &row["trust"]["publisher"]["certificate"],
        &row["publisher"]["certificate"],
    ]
}

fn pick_any<'a>(row: &'a V, keys: &[&str]) -> Option<&'a V> {
    for source in sources(row) {
        for key in keys {
            if let Some(value) = source.get(*key)
                && !value.is_null()
            {
                return Some(value);
            }
        }
    }
    None
}

fn pick_trust<'a>(row: &'a V, keys: &[&str]) -> Option<&'a V> {
    for source in trust_sources(row) {
        for key in keys {
            if let Some(value) = source.get(*key)
                && !value.is_null()
            {
                return Some(value);
            }
        }
    }
    None
}

fn bool_any(row: &V, keys: &[&str]) -> bool {
    pick_any(row, keys).and_then(V::as_bool) == Some(true)
}

fn parse_time_value(value: &V) -> Option<(String, DateTime<Utc>)> {
    let raw = value.as_str()?.trim();
    let parsed = DateTime::parse_from_rfc3339(raw).ok()?.with_timezone(&Utc);
    Some((raw.to_owned(), parsed))
}

fn expiry(dt: DateTime<Utc>, now: DateTime<Utc>) -> (i64, &'static str) {
    let seconds = (dt - now).num_seconds();
    let days = seconds.div_euclid(86_400);
    let status = if seconds <= 0 {
        "expired"
    } else if days <= 30 {
        "expiring_soon"
    } else {
        "valid"
    };
    (days, status)
}

fn normalize_cert_kind(raw: &str) -> Option<&'static str> {
    match raw {
        "x509_code_signing" | "x509" | "code_signing" => Some("x509_code_signing"),
        "ed25519" => Some("ed25519"),
        _ => None,
    }
}

fn extract_eku(value: Option<&V>) -> Vec<String> {
    let mut out = Vec::new();
    match value {
        Some(V::Array(items)) => {
            for item in items {
                if let Some(text) = item.as_str() {
                    let text = text.trim();
                    if !text.is_empty() && text.len() <= 128 && !out.contains(&text.to_owned()) {
                        out.push(text.to_owned());
                    }
                }
            }
        }
        Some(V::String(text)) => {
            for item in text.split([',', ' ', ';']) {
                let item = item.trim();
                if !item.is_empty() && item.len() <= 128 && !out.contains(&item.to_owned()) {
                    out.push(item.to_owned());
                }
            }
        }
        _ => {}
    }
    out
}

#[derive(Default)]
struct CertMetadataFields {
    cert_kind: Option<String>,
    subject: Option<String>,
    issuer: Option<String>,
    serial: Option<String>,
    spki_fingerprint: Option<String>,
    eku: Vec<String>,
    x509: bool,
}

fn certificate_metadata_fields(row: &V) -> CertMetadataFields {
    let raw_kind = non_empty_str(pick_any(
        row,
        &[
            "certKind",
            "certificateKind",
            "publisherCertKind",
            "keyKind",
        ],
    ))
    .or_else(|| {
        non_empty_str(pick_any(row, &["kind"])).filter(|kind| normalize_cert_kind(kind).is_some())
    });
    let pem = pick_any(row, &["certificatePem", "certPem", "pem", "certificate"])
        .and_then(V::as_str)
        .filter(|text| text.contains("-----BEGIN CERTIFICATE-----"));
    let parsed = pem.and_then(parse_pem_certificate);
    let parsed_meta = parsed.as_ref().and_then(|cert| cert.metadata.as_ref());
    let subject = non_empty_str(pick_any(
        row,
        &["subject", "certSubject", "certificateSubject"],
    ))
    .or_else(|| parsed_meta.map(|meta| meta.subject.clone()));
    let issuer = non_empty_str(pick_any(
        row,
        &["issuer", "certIssuer", "certificateIssuer"],
    ))
    .or_else(|| parsed_meta.map(|meta| meta.issuer.clone()));
    let serial = non_empty_str(pick_any(row, &["serial", "certSerial", "serialNumber"]))
        .or_else(|| parsed_meta.map(|meta| meta.serial.clone()));
    let spki_fingerprint = non_empty_str(pick_any(
        row,
        &["spkiFingerprint", "spkiSha256", "publicKeyFingerprint"],
    ))
    .or_else(|| parsed_meta.map(|meta| meta.spki_fingerprint.clone()));
    let mut eku = extract_eku(pick_any(row, &["eku", "extendedKeyUsage"]));
    if eku.is_empty()
        && let Some(meta) = parsed_meta
    {
        eku.extend(meta.eku.iter().cloned());
    }
    let normalized = raw_kind
        .as_deref()
        .and_then(normalize_cert_kind)
        .map(str::to_owned)
        .or_else(|| raw_kind.clone());
    let x509 = normalized.as_deref() == Some("x509_code_signing")
        || subject.is_some()
        || issuer.is_some()
        || serial.is_some()
        || spki_fingerprint.is_some()
        || !eku.is_empty()
        || parsed_meta.is_some();
    let cert_kind = if let Some(kind) = normalized {
        Some(kind)
    } else if x509 {
        Some("x509_code_signing".to_owned())
    } else {
        None
    };
    CertMetadataFields {
        cert_kind,
        subject,
        issuer,
        serial,
        spki_fingerprint,
        eku,
        x509,
    }
}

fn parse_service(row: &V, now: DateTime<Utc>) -> ServiceBase {
    let id = row["id"]
        .as_str()
        .or_else(|| row["serviceId"].as_str())
        .unwrap_or_default()
        .to_owned();
    let publisher_id = non_empty_str(pick_any(
        row,
        &["publisherId", "publisher", "publisherName"],
    ))
    .or_else(|| {
        pick_trust(row, &["id", "publisher"])
            .and_then(V::as_str)
            .filter(|s| row["trust"]["publisher"].is_object() && !s.is_empty())
            .map(str::to_owned)
    });
    let fingerprint = non_empty_str(pick_any(
        row,
        &["certFingerprint", "fingerprint", "publisherFingerprint"],
    ));
    let valid_from = pick_any(row, &["certValidFrom", "validFrom"]).and_then(parse_time_value);
    let expires_at = pick_any(row, &["certExpiresAt", "expiresAt"]).and_then(parse_time_value);
    let cert_status = non_empty_str(pick_trust(
        row,
        &[
            "certStatus",
            "publisherStatus",
            "certificateStatus",
            "status",
        ],
    ))
    .or_else(|| non_empty_str(pick_any(row, &["certStatus", "certificateStatus"])));
    let explicit_approval = non_empty_str(pick_any(row, &["approvalStatus", "trustStatus"]));
    let approval_method = non_empty_str(pick_any(row, &["approvalMethod"]));
    let trust_object = row["trust"].is_object() || row["publisherCertificate"].is_object();
    let has_cert = trust_object
        || fingerprint.is_some()
        || expires_at.is_some()
        || (publisher_id.is_some() && explicit_approval.is_some());
    let revoked = bool_any(row, &["revoked", "publisherRevoked"])
        || cert_status.as_deref() == Some("revoked")
        || matches!(explicit_approval.as_deref(), Some("revoked"));
    let cert_name = non_empty_str(pick_trust(row, &["certName", "name"]))
        .or_else(|| non_empty_str(pick_any(row, &["certName"])))
        .or_else(|| publisher_id.clone());
    let cert_display_name = non_empty_str(pick_trust(row, &["displayName"]))
        .or_else(|| non_empty_str(pick_any(row, &["certDisplayName", "displayName"])))
        .or_else(|| cert_name.clone());
    let scope =
        non_empty_str(pick_any(row, &["certScope", "scope"])).unwrap_or_else(|| "publisher".into());
    let _ = now;
    let metadata = certificate_metadata_fields(row);
    ServiceBase {
        id,
        publisher_id,
        cert_name,
        cert_display_name,
        key_id: non_empty_str(pick_any(row, &["keyId", "certKeyId"])),
        fingerprint,
        valid_from_raw: valid_from.as_ref().map(|(raw, _)| raw.clone()),
        expires_at_raw: expires_at.as_ref().map(|(raw, _)| raw.clone()),
        expires_at: expires_at.map(|(_, dt)| dt),
        cert_status,
        revoked,
        scope,
        explicit_approval,
        approval_method,
        allow_exec: bool_any(row, &["allowInsecureExecution"]),
        allow_updates: bool_any(row, &["allowInsecureUpdates"]),
        has_cert,
        insecure_reason: non_empty_str(pick_any(row, &["insecureReason"])),
        cert_kind: metadata.cert_kind,
        subject: metadata.subject,
        issuer: metadata.issuer,
        serial: metadata.serial,
        spki_fingerprint: metadata.spki_fingerprint,
        eku: metadata.eku,
        x509_metadata: metadata.x509,
    }
}

impl ServiceProjection {
    fn from_row(row: &V, now: DateTime<Utc>) -> Self {
        let base = parse_service(row, now);
        let explicit_expired = matches!(base.explicit_approval.as_deref(), Some("expired"));
        let explicit_revoked =
            base.revoked || matches!(base.explicit_approval.as_deref(), Some("revoked"));
        let expired = explicit_expired
            || base.expires_at.is_some_and(|dt| dt <= now)
            || base.cert_status.as_deref() == Some("expired");
        let disabled = base.cert_status.as_deref() == Some("disabled");
        let approved = match base.explicit_approval.as_deref() {
            Some("approved") => true,
            Some("awaiting_approval" | "expired" | "revoked" | "insecure_override") => false,
            _ => base.approval_method.is_some(),
        };
        let expiry_status = base.expires_at.map(|dt| expiry(dt, now).1);
        let days = base.expires_at.map(|dt| expiry(dt, now).0);
        let mut projection = Self {
            service_id: base.id.clone(),
            base,
            approval_status: "approved".into(),
            approval_method: None,
            certified: false,
            revoked: explicit_revoked,
            expired,
            disabled,
            cert_expiry_status: expiry_status,
            days_until_expiry: days,
            allow_exec: false,
            allow_updates: false,
            insecure_reason: None,
            approved,
        };
        projection.certified = projection.base.has_cert;
        projection.allow_exec = projection.base.allow_exec;
        projection.allow_updates = projection.base.allow_updates;
        projection.insecure_reason = projection.base.insecure_reason.clone();
        projection.approval_method = projection.base.approval_method.clone();
        if projection.base.explicit_approval.as_deref() == Some("insecure_override") {
            projection.allow_exec = true;
        }
        projection.finalize();
        projection
    }

    fn finalize(&mut self) {
        if !self.certified {
            self.approval_status = "approved".into();
            if self.allow_exec || self.allow_updates {
                self.approval_status = "insecure_override".into();
            }
            return;
        }
        self.approval_status = if self.allow_exec {
            "insecure_override".into()
        } else if self.revoked {
            "revoked".into()
        } else if self.expired {
            "expired".into()
        } else if self.approved {
            "approved".into()
        } else {
            "awaiting_approval".into()
        };
    }

    fn cert_status(&self) -> &'static str {
        if self.revoked {
            "revoked"
        } else if self.disabled {
            "disabled"
        } else if self.expired {
            "expired"
        } else {
            "active"
        }
    }

    fn insecure_warning(&self) -> Option<String> {
        match (self.allow_exec, self.allow_updates) {
            (true, true) => Some(
                "Insecure execution and update overrides enabled for this service; publisher certificate verification is bypassed."
                    .into(),
            ),
            (true, false) => Some(
                "Insecure execution override enabled for this service; publisher certificate verification is bypassed."
                    .into(),
            ),
            (false, true) => Some(
                "Insecure update override enabled for this service; publisher certificate verification is bypassed for updates."
                    .into(),
            ),
            (false, false) => None,
        }
    }

    fn attach_certificate_metadata(&self, row: &mut V) {
        let x509 =
            self.base.x509_metadata || self.base.cert_kind.as_deref() == Some("x509_code_signing");
        if let Some(kind) = &self.base.cert_kind {
            row["certKind"] = json!(kind);
        }
        if x509 {
            row["subject"] = json!(self.base.subject);
            row["issuer"] = json!(self.base.issuer);
            row["serial"] = json!(self.base.serial);
            row["eku"] = json!(self.base.eku);
            row["spkiFingerprint"] = json!(self.base.spki_fingerprint);
        }
    }

    fn service_row(&self) -> V {
        let mut row = json!({
            "serviceId": self.service_id,
            "approvalStatus": self.approval_status,
            "publisherId": self.base.publisher_id,
            "keyId": self.base.key_id,
            "certFingerprint": self.base.fingerprint,
            "certExpiresAt": self.base.expires_at_raw,
            "certExpiryStatus": self.cert_expiry_status,
            "allowInsecureExecution": self.allow_exec,
            "allowInsecureUpdates": self.allow_updates,
            "insecureWarning": self.insecure_warning(),
        });
        self.attach_certificate_metadata(&mut row);
        let x509 =
            self.base.x509_metadata || self.base.cert_kind.as_deref() == Some("x509_code_signing");
        if x509 {
            row["fingerprint"] = json!(self.base.fingerprint);
            row["expiresAt"] = json!(self.base.expires_at_raw);
            row["daysUntilExpiry"] = json!(self.days_until_expiry);
            row["expiryStatus"] = json!(self.cert_expiry_status);
        }
        row
    }

    fn publisher_row(&self) -> Option<V> {
        if !self.certified {
            return None;
        }
        let publisher_id = self.base.publisher_id.clone()?;
        let fingerprint = self.base.fingerprint.clone().or_else(|| {
            Some(format!(
                "{:x}",
                Sha256::digest(format!(
                    "{}:{}",
                    publisher_id,
                    self.base.expires_at_raw.as_deref().unwrap_or("")
                ))
            ))
        })?;
        let days = self.days_until_expiry.unwrap_or_else(|| {
            self.base
                .expires_at
                .map(|dt| expiry(dt, Utc::now()).0)
                .unwrap_or(-1)
        });
        let expiry_status = self.cert_expiry_status.unwrap_or({
            if self.expired {
                "expired"
            } else if days <= 30 {
                "expiring_soon"
            } else {
                "valid"
            }
        });
        let status = if self.revoked {
            "revoked"
        } else if self.disabled {
            "disabled"
        } else if self.expired {
            "expired"
        } else {
            "active"
        };
        let mut row = json!({
            "id": publisher_id,
            "name": self.base.cert_name.as_deref().unwrap_or(&publisher_id),
            "displayName": self.base.cert_display_name.as_deref().unwrap_or(self.base.cert_name.as_deref().unwrap_or(&publisher_id)),
            "kind": "publisher",
            "namespace": "trust/publishers",
            "fingerprint": fingerprint,
            "status": status,
            "validFrom": self.base.valid_from_raw,
            "expiresAt": self.base.expires_at_raw,
            "daysUntilExpiry": days,
            "expiryStatus": expiry_status,
            "scope": self.base.scope,
            "approvalMethod": self.approval_method,
        });
        self.attach_certificate_metadata(&mut row);
        Some(row)
    }

    fn write_projection(&self, row: &mut V) {
        if !self.certified && !self.base.has_cert && !self.allow_exec && !self.allow_updates {
            return;
        }
        row["publisherId"] = json!(self.base.publisher_id);
        row["keyId"] = json!(self.base.key_id);
        row["certFingerprint"] = json!(self.base.fingerprint);
        row["certValidFrom"] = json!(self.base.valid_from_raw);
        row["certExpiresAt"] = json!(self.base.expires_at_raw);
        row["certStatus"] = json!(self.cert_status());
        row["certScope"] = json!(self.base.scope);
        row["certName"] = json!(self.base.cert_name);
        row["certDisplayName"] = json!(self.base.cert_display_name);
        row["approvalStatus"] = json!(self.approval_status);
        row["approvalMethod"] = json!(self.approval_method);
        row["publisherRevoked"] = json!(self.revoked);
        row["allowInsecureExecution"] = json!(self.allow_exec);
        row["allowInsecureUpdates"] = json!(self.allow_updates);
        row["insecureReason"] = json!(self.insecure_reason);
        row["insecureWarning"] = json!(self.insecure_warning());
        row["certExpiryStatus"] = json!(self.cert_expiry_status);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PublisherOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    approved: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    revoked: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ServiceOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    approved: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    publisher_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    allow_insecure_execution: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    allow_insecure_updates: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    insecure_reason: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustState {
    #[serde(default)]
    publishers: BTreeMap<String, PublisherOverride>,
    #[serde(default)]
    services: BTreeMap<String, ServiceOverride>,
    #[serde(default)]
    audit: Vec<V>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredTrustState {
    schema: String,
    state: TrustState,
}

impl TrustState {
    /// Decode only the owner document; absence is an empty, nonauthoritative state.
    pub fn from_document(value: Option<V>) -> anyhow::Result<Self> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        anyhow::ensure!(
            serde_json::to_vec(&value)?.len() <= 128 * 1024,
            "trust state too large"
        );
        let state = value
            .get("state")
            .and_then(V::as_object)
            .ok_or_else(|| anyhow::anyhow!("invalid trust state"))?;
        anyhow::ensure!(
            state.len() == 3
                && ["publishers", "services", "audit"]
                    .iter()
                    .all(|key| state.contains_key(*key)),
            "invalid trust state sections"
        );
        let record: StoredTrustState = serde_json::from_value(value)?;
        anyhow::ensure!(
            record.schema == "service-lasso.trust-state.v1",
            "unsupported trust state"
        );
        record.state.validate_document()?;
        Ok(record.state)
    }

    /// Serialize the exact owner state after validation, never a caller-selected record.
    pub fn document(&self) -> anyhow::Result<V> {
        self.validate_document()?;
        let value = serde_json::to_value(StoredTrustState {
            schema: "service-lasso.trust-state.v1".into(),
            state: self.clone(),
        })?;
        anyhow::ensure!(
            serde_json::to_vec(&value)?.len() <= 128 * 1024,
            "trust state too large"
        );
        Ok(value)
    }

    fn validate_document(&self) -> anyhow::Result<()> {
        fn text(value: &str, max: usize, empty: bool) -> bool {
            (empty || !value.trim().is_empty())
                && value.len() <= max
                && !value.chars().any(char::is_control)
        }
        fn optional(value: &Option<String>) -> bool {
            value.as_deref().is_none_or(|value| text(value, 512, false))
        }
        fn method(value: &Option<String>) -> bool {
            value
                .as_deref()
                .is_none_or(|value| matches!(value, "operator" | "auto_approved"))
        }
        fn audit(value: &V) -> bool {
            const KEYS: [&str; 14] = [
                "id",
                "timestamp",
                "source",
                "action",
                "actor",
                "subject",
                "serviceId",
                "publisherId",
                "approvalMethod",
                "outcome",
                "statusCode",
                "summary",
                "reason",
                "correlationId",
            ];
            let Some(row) = value.as_object() else {
                return false;
            };
            if row.len() != KEYS.len() || !KEYS.iter().all(|key| row.contains_key(*key)) {
                return false;
            }
            if ![
                "id",
                "timestamp",
                "source",
                "action",
                "actor",
                "subject",
                "outcome",
                "summary",
                "correlationId",
            ]
            .iter()
            .all(|key| {
                row[*key]
                    .as_str()
                    .is_some_and(|value| text(value, 1024, false))
            }) {
                return false;
            }
            if !["serviceId", "publisherId"].iter().all(|key| {
                row[*key].is_null()
                    || row[*key]
                        .as_str()
                        .is_some_and(|value| text(value, 512, false))
            }) {
                return false;
            }
            if !(row["reason"].is_null()
                || row["reason"]
                    .as_str()
                    .is_some_and(|value| text(value, 512, true)))
            {
                return false;
            }
            if !(row["approvalMethod"].is_null()
                || matches!(
                    row["approvalMethod"].as_str(),
                    Some("operator" | "auto_approved")
                ))
            {
                return false;
            }
            row["source"] == "trust-api"
                && row["outcome"] == "success"
                && row["statusCode"] == 200
                && matches!(
                    row["action"].as_str(),
                    Some(
                        "trust.publisher.approved"
                            | "trust.publisher.auto_approved"
                            | "trust.publisher.revoked"
                            | "trust.service.insecure_updated"
                    )
                )
                && row["timestamp"]
                    .as_str()
                    .is_some_and(|value| DateTime::parse_from_rfc3339(value).is_ok())
        }
        anyhow::ensure!(
            self.publishers.len() <= 2048
                && self.services.len() <= 2048
                && self.audit.len() <= 256
                && self.audit.iter().all(audit),
            "invalid trust state limits or audit"
        );
        for (id, item) in &self.publishers {
            anyhow::ensure!(
                text(id, 512, false) && method(&item.approved) && optional(&item.fingerprint),
                "invalid publisher trust"
            );
        }
        for (id, item) in &self.services {
            anyhow::ensure!(
                text(id, 512, false)
                    && method(&item.approved)
                    && optional(&item.publisher_id)
                    && optional(&item.fingerprint)
                    && optional(&item.insecure_reason),
                "invalid service trust"
            );
        }
        Ok(())
    }

    pub fn audit_events(&self) -> &[V] {
        &self.audit
    }

    fn apply_to_projection(&self, projection: &mut ServiceProjection) {
        // Inventory status is descriptive, not evidence that this exact certificate
        // was approved by this owner. Reconstruct approval only from bound state.
        if projection.certified {
            projection.approved = false;
            projection.approval_method = None;
        }
        if let Some(publisher) = &projection.base.publisher_id
            && let Some(over) = self.publishers.get(publisher)
        {
            if over.revoked {
                projection.revoked = true;
            }
            if let Some(method) = &over.approved
                && over.fingerprint.is_some()
                && over.fingerprint == projection.base.fingerprint
            {
                projection.approved = true;
                projection.approval_method = Some(method.clone());
            }
        }
        if let Some(over) = self.services.get(&projection.service_id) {
            if let Some(method) = &over.approved
                && over.publisher_id.is_some()
                && over.fingerprint.is_some()
                && over.publisher_id == projection.base.publisher_id
                && over.fingerprint == projection.base.fingerprint
            {
                projection.approved = true;
                projection.approval_method = Some(method.clone());
            }
            if let Some(value) = over.allow_insecure_execution {
                projection.allow_exec = value;
            }
            if let Some(value) = over.allow_insecure_updates {
                projection.allow_updates = value;
            }
            if let Some(reason) = &over.insecure_reason {
                projection.insecure_reason = Some(reason.clone());
            }
        }
        projection.finalize();
    }

    fn project_row(&self, row: &V, now: DateTime<Utc>) -> ServiceProjection {
        let mut projection = ServiceProjection::from_row(row, now);
        self.apply_to_projection(&mut projection);
        projection
    }

    /// Overlay current owner-side approval/revocation/insecure decisions onto projected
    /// service rows before policy evaluation or owner readback.
    pub fn apply_to_query(&self, q: &mut Query) {
        let now = Utc::now();
        for row in &mut q.services {
            let projection = self.project_row(row, now);
            projection.write_projection(row);
        }
    }

    pub fn apply_to_services(&self, services: &mut [V]) {
        let now = Utc::now();
        for row in services {
            let projection = self.project_row(row, now);
            projection.write_projection(row);
        }
    }

    fn record_event(&mut self, event: V) {
        if self.audit.len() >= 256 {
            self.audit.remove(0);
        }
        self.audit.push(event);
    }

    fn approve(
        &mut self,
        service: Option<&str>,
        publisher: Option<&str>,
        fingerprint: Option<&str>,
        method: &str,
    ) {
        let (Some(publisher), Some(fingerprint)) = (publisher, fingerprint) else {
            return;
        };
        let entry = self.publishers.entry(publisher.to_owned()).or_default();
        entry.approved = Some(method.to_owned());
        entry.fingerprint = Some(fingerprint.to_owned());
        if let Some(service) = service {
            let entry = self.services.entry(service.to_owned()).or_default();
            entry.approved = Some(method.to_owned());
            entry.publisher_id = Some(publisher.to_owned());
            entry.fingerprint = Some(fingerprint.to_owned());
        }
    }

    /// Commit the state change represented by a successful trust route decision.
    pub fn commit(&mut self, q: &Query, result: &V) {
        if let Some(auto) = result.get("autoApproval").filter(|v| v.is_object()) {
            self.commit_auto_approval(auto);
            return;
        }
        let Some(route) = route(&q.method, &q.target) else {
            return;
        };
        let now = Utc::now();
        match route {
            Route::Approve(id) => {
                let method = approval_method(&q.body).unwrap_or_else(|| "operator".into());
                let projection = q
                    .services
                    .iter()
                    .find(|row| row["id"] == id || row["serviceId"] == id)
                    .map(|row| self.project_row(row, now));
                self.approve(
                    Some(&id),
                    projection
                        .as_ref()
                        .and_then(|p| p.base.publisher_id.as_deref()),
                    projection
                        .as_ref()
                        .and_then(|p| p.base.fingerprint.as_deref()),
                    &method,
                );
                if let Some(event) = result.get("auditEvent").cloned() {
                    self.record_event(event);
                }
            }
            Route::Revoke(id) => {
                let entry = self.publishers.entry(id).or_default();
                entry.revoked = true;
                if let Some(event) = result.get("auditEvent").cloned() {
                    self.record_event(event);
                }
            }
            Route::Insecure(id) => {
                let entry = self.services.entry(id).or_default();
                if let Some(value) = q.body.get("allowInsecureExecution").and_then(V::as_bool) {
                    entry.allow_insecure_execution = Some(value);
                }
                if let Some(value) = q.body.get("allowInsecureUpdates").and_then(V::as_bool) {
                    entry.allow_insecure_updates = Some(value);
                }
                if let Some(reason) = non_empty_str(q.body.get("reason")) {
                    entry.insecure_reason = Some(reason);
                }
                if let Some(event) = result.get("auditEvent").cloned() {
                    self.record_event(event);
                }
            }
            Route::Certificates | Route::Services | Route::Invalid(_) => (),
        }
    }

    fn commit_auto_approval(&mut self, auto: &V) {
        let method = auto["approvalMethod"].as_str().unwrap_or("auto_approved");
        let service = auto["serviceId"].as_str();
        let publisher = auto["publisherId"].as_str();
        self.approve(service, publisher, auto["certFingerprint"].as_str(), method);
        if let Some(event) = auto.get("auditEvent").cloned()
            && event.is_object()
        {
            self.record_event(event);
        }
    }

    fn commit_service_decision(&mut self, q: &Query, result: &V) {
        if q.method != "POST" {
            return;
        }
        let Some((id, _)) = start_target(&q.method, &q.target) else {
            return;
        };
        if result.get("autoApproval").is_some() {
            let _ = id;
            self.commit(q, result);
        }
    }

    /// Owner-side handler for an already-overlaid trust route query.
    pub fn handle(&mut self, q: &Query) -> Option<Decision> {
        let route = route(&q.method, &q.target)?;
        let decision = evaluate(q, route);
        if decision.status == 200 {
            self.commit(q, &decision.result);
        }
        Some(decision)
    }

    /// Full test/owner helper: overlay current state, evaluate, and commit mutations.
    pub fn decide(&mut self, q: &Query) -> anyhow::Result<Decision> {
        let mut local = q.clone();
        self.apply_to_query(&mut local);
        if let Some(route) = route(&local.method, &local.target) {
            let decision = evaluate(&local, route);
            if decision.status == 200 {
                self.commit(&local, &decision.result);
            }
            return Ok(decision);
        }
        let decision = local.decide()?;
        if decision.status == 200 {
            self.commit_service_decision(&local, &decision.result);
        }
        Ok(decision)
    }

    /// Explicit auto-approval on start/restart, prepared before policy evaluation.
    /// Returns an audit event when approval transitioned, or a bounded 409 refusal.
    pub fn prepare_start(
        &mut self,
        q: &mut Query,
        service_id: &str,
        body: &V,
    ) -> std::result::Result<Option<V>, (u16, V)> {
        if !valid_start_body(body, true) {
            return Err((
                400,
                json!({"error":"invalid_or_unconfirmed_action","code":"invalid_or_unconfirmed_action"}),
            ));
        }
        let now = Utc::now();
        let Some(row) = q
            .services
            .iter()
            .find(|row| row["id"] == service_id || row["serviceId"] == service_id)
            .cloned()
        else {
            return Ok(None);
        };
        let projection = self.project_row(&row, now);
        if !projection.certified || projection.allow_exec {
            return Ok(None);
        }
        match projection.approval_status.as_str() {
            "awaiting_approval" => {}
            "expired" => {
                return Err((
                    409,
                    json!({
                        "error":"certificate_expired",
                        "code":"certificate_expired",
                        "message":"publisher certificate has expired"
                    }),
                ));
            }
            "revoked" => {
                return Err((
                    409,
                    json!({
                        "error":"publisher_revoked",
                        "code":"publisher_revoked",
                        "message":"publisher certificate has been revoked"
                    }),
                ));
            }
            _ => return Ok(None),
        }
        if projection.base.publisher_id.is_none() || projection.base.fingerprint.is_none() {
            return Err((
                409,
                json!({"error":"publisher_identity_unavailable","code":"publisher_identity_unavailable"}),
            ));
        }
        let publisher = projection.base.publisher_id.clone();
        let event = audit_event(
            "trust.publisher.auto_approved",
            role_actor(q.role),
            service_id,
            Some(service_id),
            &format!("Publisher certificate auto-approved for {service_id}."),
            None,
            &q.request_id,
            Some("auto_approved"),
            publisher.as_deref(),
        );
        self.approve(
            Some(service_id),
            publisher.as_deref(),
            projection.base.fingerprint.as_deref(),
            "auto_approved",
        );
        self.record_event(event.clone());
        self.apply_to_query(q);
        Ok(Some(event))
    }

    /// Explicitly auto-approve all pending, valid services during gateway startup when
    /// the operator passed `--auto-approve`.
    pub fn auto_approve_pending(&mut self, services: &[V], request_id: &str) -> usize {
        let now = Utc::now();
        let mut count = 0;
        for row in services {
            let projection = self.project_row(row, now);
            if !projection.certified
                || projection.allow_exec
                || projection.approval_status != "awaiting_approval"
                || projection.base.publisher_id.is_none()
                || projection.base.fingerprint.is_none()
            {
                continue;
            }
            let event = audit_event(
                "trust.publisher.auto_approved",
                "local-admin-token",
                &projection.service_id,
                Some(&projection.service_id),
                &format!(
                    "Publisher certificate auto-approved for {}.",
                    projection.service_id
                ),
                None,
                request_id,
                Some("auto_approved"),
                projection.base.publisher_id.as_deref(),
            );
            self.approve(
                Some(&projection.service_id),
                projection.base.publisher_id.as_deref(),
                projection.base.fingerprint.as_deref(),
                "auto_approved",
            );
            self.record_event(event);
            count += 1;
        }
        count
    }

    /// Services that remain blocked from start after applying current trust state.
    pub fn blocked_services(&self, services: &[V]) -> Vec<String> {
        let now = Utc::now();
        services
            .iter()
            .map(|row| self.project_row(row, now))
            .filter(|p| {
                p.certified
                    && !p.allow_exec
                    && matches!(
                        p.approval_status.as_str(),
                        "awaiting_approval" | "expired" | "revoked"
                    )
            })
            .map(|p| p.service_id)
            .collect()
    }
}

fn valid_start_body(body: &V, allow_auto: bool) -> bool {
    let Some(object) = body.as_object() else {
        return false;
    };
    let allowed = allow_auto && object.contains_key("autoApprove");
    if object.get("confirm") != Some(&json!(true)) {
        return false;
    }
    if object.keys().any(|key| {
        !matches!(key.as_str(), "confirm" | "autoApprove")
            || (key == "autoApprove" && !allowed)
            || (key == "autoApprove" && !body["autoApprove"].is_boolean())
    }) {
        return false;
    }
    true
}

fn approval_method(body: &V) -> Option<String> {
    let object = body.as_object()?;
    if object.is_empty() {
        return Some("operator".into());
    }
    if object
        .keys()
        .any(|key| !matches!(key.as_str(), "approvalMethod" | "reason"))
    {
        return None;
    }
    let method = match object.get("approvalMethod") {
        None => "operator",
        Some(value) => match value.as_str() {
            Some("operator" | "auto_approved") => value.as_str().unwrap(),
            _ => return None,
        },
    };
    if let Some(reason) = object.get("reason")
        && (!reason.is_string()
            || reason
                .as_str()
                .is_some_and(|s| s.len() > 512 || s.chars().any(char::is_control)))
    {
        return None;
    }
    Some(method.into())
}

fn valid_optional_reason_body(body: &V) -> bool {
    if body.is_null() {
        return true;
    }
    let Some(object) = body.as_object() else {
        return false;
    };
    object.keys().all(|key| key == "reason")
        && object.get("reason").is_none_or(|reason| {
            reason.is_string()
                && reason
                    .as_str()
                    .is_some_and(|s| s.len() <= 512 && !s.chars().any(char::is_control))
        })
}

fn valid_insecure_body(body: &V) -> Option<(Option<bool>, Option<bool>, String)> {
    let object = body.as_object()?;
    if object.keys().any(|key| {
        !matches!(
            key.as_str(),
            "allowInsecureExecution" | "allowInsecureUpdates" | "reason"
        )
    }) {
        return None;
    }
    let exec = match object.get("allowInsecureExecution") {
        None => None,
        Some(value) => Some(value.as_bool()?),
    };
    let updates = match object.get("allowInsecureUpdates") {
        None => None,
        Some(value) => Some(value.as_bool()?),
    };
    if exec.is_none() && updates.is_none() {
        return None;
    }
    let reason = match object.get("reason") {
        None => String::new(),
        Some(value) => {
            let value = value.as_str()?;
            if value.len() > 512 || value.chars().any(char::is_control) {
                return None;
            }
            value.trim().to_owned()
        }
    };
    if (exec == Some(true) || updates == Some(true)) && reason.is_empty() {
        return None;
    }
    Some((exec, updates, reason))
}

fn role_actor(role: Role) -> &'static str {
    match role {
        Role::Admin => "local-admin-token",
        Role::RuntimeAdmin => "runtime-admin-token",
        Role::Lifecycle => "lifecycle-token",
        Role::Observer => "local-observer-token",
        Role::Updates => "updates-token",
        Role::AuditReader => "audit-reader-token",
        Role::Configuration => "configuration-token",
        Role::McpReader => "mcp-reader-token",
        Role::LogReader => "log-reader-token",
        Role::Anonymous => "anonymous",
    }
}

#[allow(clippy::too_many_arguments)]
fn audit_event(
    action: &str,
    actor: &str,
    subject: &str,
    service_id: Option<&str>,
    summary: &str,
    reason: Option<&str>,
    request_id: &str,
    approval_method: Option<&str>,
    publisher_id: Option<&str>,
) -> V {
    json!({
        "id": format!("trust-{request_id}"),
        "timestamp": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        "source": "trust-api",
        "action": action,
        "actor": actor,
        "subject": subject,
        "serviceId": service_id,
        "publisherId": publisher_id,
        "approvalMethod": approval_method,
        "outcome": "success",
        "statusCode": 200,
        "summary": summary,
        "reason": reason,
        "correlationId": request_id,
    })
}

fn response(q: &Query, status: u16, result: V) -> Decision {
    Decision {
        epoch: q.epoch,
        revision: q.revision,
        request_id: q.request_id.clone(),
        status,
        result,
        effect: None,
    }
}

fn reject(q: &Query, status: u16, code: &str) -> Decision {
    response(q, status, json!({"error":code,"code":code}))
}

fn reject_message(q: &Query, status: u16, code: &str, message: &str) -> Decision {
    response(
        q,
        status,
        json!({"error":code,"code":code,"message":message}),
    )
}

fn read_allowed(role: Role) -> bool {
    matches!(
        role,
        Role::Admin
            | Role::RuntimeAdmin
            | Role::Observer
            | Role::Lifecycle
            | Role::Updates
            | Role::AuditReader
    )
}

fn mutation_allowed(route: &Route, role: Role) -> bool {
    match route {
        Route::Approve(_) => matches!(role, Role::Admin | Role::RuntimeAdmin | Role::Lifecycle),
        Route::Revoke(_) | Route::Insecure(_) => {
            matches!(role, Role::Admin | Role::RuntimeAdmin)
        }
        _ => false,
    }
}

fn find_projection<'a>(
    projections: &'a [ServiceProjection],
    id: &str,
) -> Option<&'a ServiceProjection> {
    projections
        .iter()
        .find(|p| p.service_id == id || p.base.id == id)
}

fn extra_certificates(q: &Query, now: DateTime<Utc>) -> Vec<V> {
    let Some(source) = q.body.get("trustSource") else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    if let Some(list) = source
        .get("certificates")
        .or_else(|| source.get("tls"))
        .and_then(V::as_array)
    {
        for item in list {
            if let Some(row) = tls_certificate_row(item, now) {
                rows.push(row);
            }
        }
    }
    if let Some(list) = source.get("publishers").and_then(V::as_array) {
        for item in list {
            if let Some(row) = publisher_source_row(item, now) {
                rows.push(row);
            }
        }
    }
    rows
}

fn normalize_kind(raw: &str) -> Option<&'static str> {
    match raw {
        "publisher" => Some("publisher"),
        "x509_code_signing" | "x509" | "code_signing" => Some("publisher"),
        "tls_root_ca" | "root" | "root_ca" | "authority" => Some("tls_root_ca"),
        "tls_leaf" | "leaf" => Some("tls_leaf"),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn certificate_row(
    kind: &'static str,
    id: &str,
    name: &str,
    display_name: &str,
    fingerprint: &str,
    status: &str,
    valid_from: Option<&str>,
    expires_at: Option<&str>,
    expires_parsed: Option<DateTime<Utc>>,
    scope: &str,
    approval_method: Option<&str>,
    now: DateTime<Utc>,
) -> Option<V> {
    let expires = expires_parsed.or_else(|| {
        expires_at.and_then(|raw| {
            DateTime::parse_from_rfc3339(raw)
                .ok()
                .map(|d| d.with_timezone(&Utc))
        })
    });
    let (days, expiry_status) = match expires {
        Some(dt) => {
            let (days, status) = expiry(dt, now);
            (days, status)
        }
        None => (-1, "expired"),
    };
    let status = if matches!(status, "revoked" | "disabled") {
        status
    } else if status == "expired" || expiry_status == "expired" {
        "expired"
    } else {
        "active"
    };
    Some(json!({
        "id": id,
        "name": name,
        "displayName": display_name,
        "kind": kind,
        "namespace": if kind == "publisher" { "trust/publishers" } else { "trust/tls" },
        "fingerprint": fingerprint,
        "status": status,
        "validFrom": valid_from,
        "expiresAt": expires_at,
        "daysUntilExpiry": days,
        "expiryStatus": expiry_status,
        "scope": scope,
        "approvalMethod": approval_method,
    }))
}

fn publisher_source_row(item: &V, now: DateTime<Utc>) -> Option<V> {
    let id = non_empty_str(item.get("id").or_else(|| item.get("publisherId")))?;
    let fingerprint = non_empty_str(item.get("fingerprint"))?;
    let kind = normalize_kind(item.get("kind").and_then(V::as_str).unwrap_or("publisher"))?;
    let status = item
        .get("status")
        .and_then(V::as_str)
        .filter(|s| matches!(*s, "active" | "disabled" | "revoked" | "expired"))
        .unwrap_or("active");
    let expires_raw = item
        .get("expiresAt")
        .and_then(V::as_str)
        .filter(|s| DateTime::parse_from_rfc3339(s).is_ok());
    let mut row = certificate_row(
        kind,
        &id,
        item.get("name").and_then(V::as_str).unwrap_or(&id),
        item.get("displayName").and_then(V::as_str).unwrap_or(&id),
        &fingerprint,
        status,
        item.get("validFrom").and_then(V::as_str),
        expires_raw,
        None,
        item.get("scope").and_then(V::as_str).unwrap_or("publisher"),
        item.get("approvalMethod").and_then(V::as_str),
        now,
    )?;
    let metadata = certificate_metadata_fields(item);
    if let Some(kind) = &metadata.cert_kind {
        row["certKind"] = json!(kind);
    }
    let x509 = metadata.x509 || metadata.cert_kind.as_deref() == Some("x509_code_signing");
    if x509 {
        row["subject"] = json!(metadata.subject);
        row["issuer"] = json!(metadata.issuer);
        row["serial"] = json!(metadata.serial);
        row["eku"] = json!(metadata.eku);
        row["spkiFingerprint"] = json!(metadata.spki_fingerprint);
    }
    Some(row)
}

fn tls_certificate_row(item: &V, now: DateTime<Utc>) -> Option<V> {
    let kind = normalize_kind(item.get("kind").and_then(V::as_str)?)?;
    let id = non_empty_str(item.get("id")).unwrap_or_else(|| match kind {
        "tls_root_ca" => "vault-tls-root".into(),
        "tls_leaf" => "vault-tls-leaf".into(),
        _ => "certificate".into(),
    });
    let pem = item.get("pem").and_then(V::as_str);
    let parsed = pem.and_then(parse_pem_certificate);
    let fingerprint = non_empty_str(item.get("fingerprint")).or_else(|| {
        parsed
            .as_ref()
            .map(|cert| format!("{:x}", Sha256::digest(&cert.der)))
    })?;
    let valid_from = non_empty_str(item.get("validFrom")).or_else(|| {
        parsed
            .as_ref()
            .map(|c| c.not_before.to_rfc3339_opts(SecondsFormat::Millis, true))
    });
    let expires_at = non_empty_str(item.get("expiresAt")).or_else(|| {
        parsed
            .as_ref()
            .map(|c| c.not_after.to_rfc3339_opts(SecondsFormat::Millis, true))
    });
    let expires_parsed = expires_at
        .as_deref()
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|d| d.with_timezone(&Utc))
        .or_else(|| parsed.as_ref().map(|c| c.not_after));
    let name = non_empty_str(item.get("name")).unwrap_or_else(|| match kind {
        "tls_root_ca" => "Vault TLS Root CA".into(),
        _ => "Vault TLS Leaf".into(),
    });
    let display_name = non_empty_str(item.get("displayName")).unwrap_or_else(|| name.clone());
    let status = item
        .get("status")
        .and_then(V::as_str)
        .filter(|s| matches!(*s, "active" | "disabled" | "revoked" | "expired"))
        .unwrap_or("active");
    certificate_row(
        kind,
        &id,
        &name,
        &display_name,
        &fingerprint,
        status,
        valid_from.as_deref(),
        expires_at.as_deref(),
        expires_parsed,
        item.get("scope").and_then(V::as_str).unwrap_or("vault/tls"),
        item.get("approvalMethod")
            .and_then(V::as_str)
            .or(Some("system")),
        now,
    )
}

fn evaluate(q: &Query, route: Route) -> Decision {
    if q.role == Role::Anonymous {
        return reject(q, 401, "authentication_required");
    }
    if let Route::Invalid(kind) = route {
        return reject(
            q,
            400,
            match kind {
                "service" => "invalid_service_id",
                "publisher" => "invalid_publisher_id",
                _ => "invalid_request",
            },
        );
    }
    if route.is_mutation() {
        if !mutation_allowed(&route, q.role) {
            return reject(q, 403, "permission_denied");
        }
    } else if !read_allowed(q.role) {
        return reject(q, 403, "permission_denied");
    }
    let now = Utc::now();
    let mut projections: Vec<_> = q
        .services
        .iter()
        .map(|row| ServiceProjection::from_row(row, now))
        .collect();
    // When callers use Query::decide directly without a TrustState overlay, recompute
    // canonical state from the row's own explicit/current metadata.
    for projection in &mut projections {
        projection.finalize();
    }
    match route {
        Route::Certificates => {
            let mut certificates: Vec<V> = projections
                .iter()
                .filter_map(|p| p.publisher_row())
                .collect();
            let mut seen = BTreeSet::new();
            certificates.retain(|row| {
                seen.insert(
                    row["id"].as_str().unwrap_or("").to_owned()
                        + ":"
                        + row["fingerprint"].as_str().unwrap_or(""),
                )
            });
            certificates.extend(extra_certificates(q, now));
            certificates.sort_by(|a, b| {
                a["kind"]
                    .as_str()
                    .cmp(&b["kind"].as_str())
                    .then(a["id"].as_str().cmp(&b["id"].as_str()))
            });
            response(q, 200, json!({"certificates": certificates}))
        }
        Route::Services => {
            let services: Vec<_> = projections.iter().map(|p| p.service_row()).collect();
            response(q, 200, json!({"services": services}))
        }
        Route::Approve(id) => {
            let Some(projection) = find_projection(&projections, &id) else {
                return reject(q, 400, "invalid_service_id");
            };
            let Some(method) = approval_method(&q.body) else {
                return reject(q, 400, "invalid_request");
            };
            if projection.base.publisher_id.is_none() || projection.base.fingerprint.is_none() {
                return reject(q, 409, "publisher_identity_unavailable");
            }
            if projection.expired {
                return reject_message(
                    q,
                    409,
                    "certificate_expired",
                    "publisher certificate has expired",
                );
            }
            if projection.revoked {
                return reject_message(
                    q,
                    409,
                    "publisher_revoked",
                    "publisher certificate has been revoked",
                );
            }
            let mut updated = projection.clone();
            updated.approved = true;
            updated.approval_method = Some(method.clone());
            updated.finalize();
            let action = if method == "auto_approved" {
                "trust.publisher.auto_approved"
            } else {
                "trust.publisher.approved"
            };
            let reason = q.body.get("reason").and_then(V::as_str).map(str::to_owned);
            let event = audit_event(
                action,
                role_actor(q.role),
                &id,
                Some(&id),
                &format!(
                    "Publisher certificate {} for {id}.",
                    if method == "auto_approved" {
                        "auto-approved"
                    } else {
                        "approved"
                    }
                ),
                reason.as_deref(),
                &q.request_id,
                Some(&method),
                updated.base.publisher_id.as_deref(),
            );
            response(
                q,
                200,
                json!({
                    "service": updated.service_row(),
                    "approvalMethod": method,
                    "auditEvent": event,
                }),
            )
        }
        Route::Revoke(id) => {
            let publisher_exists = projections
                .iter()
                .any(|p| p.base.publisher_id.as_deref() == Some(id.as_str()));
            let source_exists = q
                .body
                .get("trustSource")
                .and_then(|s| s.get("publishers"))
                .and_then(V::as_array)
                .is_some_and(|rows| {
                    rows.iter()
                        .any(|row| row["id"].as_str() == Some(id.as_str()))
                });
            if !publisher_exists && !source_exists {
                return reject(q, 400, "invalid_publisher_id");
            }
            if !valid_optional_reason_body(&q.body) {
                return reject(q, 400, "invalid_request");
            }
            let mut updated_rows = Vec::new();
            for projection in &projections {
                if projection.base.publisher_id.as_deref() != Some(id.as_str()) {
                    continue;
                }
                let mut updated = projection.clone();
                updated.revoked = true;
                updated.finalize();
                updated_rows.push(updated.service_row());
            }
            let reason = q.body.get("reason").and_then(V::as_str).map(str::to_owned);
            let event = audit_event(
                "trust.publisher.revoked",
                role_actor(q.role),
                &id,
                None,
                &format!("Publisher certificate revoked for {id}."),
                reason.as_deref(),
                &q.request_id,
                None,
                Some(&id),
            );
            response(
                q,
                200,
                json!({
                    "publisherId": id,
                    "revoked": true,
                    "services": updated_rows,
                    "auditEvent": event,
                }),
            )
        }
        Route::Insecure(id) => {
            let Some(projection) = find_projection(&projections, &id) else {
                return reject(q, 400, "invalid_service_id");
            };
            let Some((exec, updates, reason)) = valid_insecure_body(&q.body) else {
                return reject(q, 400, "invalid_request");
            };
            let mut updated = projection.clone();
            if let Some(exec) = exec {
                updated.allow_exec = exec;
            }
            if let Some(updates) = updates {
                updated.allow_updates = updates;
            }
            if !reason.is_empty() {
                updated.insecure_reason = Some(reason.clone());
            }
            updated.finalize();
            let event = audit_event(
                "trust.service.insecure_updated",
                role_actor(q.role),
                &id,
                Some(&id),
                &format!("Insecure trust override updated for {id}."),
                (!reason.is_empty()).then_some(reason.as_str()),
                &q.request_id,
                None,
                updated.base.publisher_id.as_deref(),
            );
            response(
                q,
                200,
                json!({
                    "service": updated.service_row(),
                    "auditEvent": event,
                }),
            )
        }
        Route::Invalid(_) => unreachable!(),
    }
}

/// Stateless policy entry point for trust routes used by `Query::decide`.
pub fn decide(q: &Query) -> Option<Decision> {
    let route = route(&q.method, &q.target)?;
    Some(evaluate(q, route))
}

fn start_target(method: &str, target: &str) -> Option<(String, &'static str)> {
    if method != "POST" || target.contains('?') {
        return None;
    }
    let rest = target.strip_prefix("/api/services/")?;
    let (raw, action) = rest.split_once('/')?;
    let action = match action {
        "start" => "start",
        "restart" => "restart",
        _ => return None,
    };
    let id = decode_id(raw)?;
    Some((id, action))
}

/// Pre-start trust gate for start/restart. Returns a decision only when approval,
/// auto-approval, or refusal applies; otherwise existing routing continues unchanged.
pub fn start_gate(q: &Query) -> Option<Decision> {
    if q.role != Role::Admin {
        return None;
    }
    let (id, action) = start_target(&q.method, &q.target)?;
    if !valid_start_body(&q.body, true) {
        return None;
    }
    let row = q
        .services
        .iter()
        .find(|row| row["id"] == id || row["serviceId"] == id)?;
    let now = Utc::now();
    let projection = ServiceProjection::from_row(row, now);
    if !projection.certified || projection.allow_exec {
        return None;
    }
    let auto = q.body.get("autoApprove").and_then(V::as_bool) == Some(true);
    match projection.approval_status.as_str() {
        "awaiting_approval" if auto => {
            if projection.base.publisher_id.is_none() || projection.base.fingerprint.is_none() {
                return Some(reject(q, 409, "publisher_identity_unavailable"));
            }
            let method = "auto_approved";
            let event = audit_event(
                "trust.publisher.auto_approved",
                role_actor(q.role),
                &id,
                Some(&id),
                &format!("Publisher certificate auto-approved for {id}."),
                None,
                &q.request_id,
                Some(method),
                projection.base.publisher_id.as_deref(),
            );
            Some(Decision {
                epoch: q.epoch,
                revision: q.revision,
                request_id: q.request_id.clone(),
                status: 200,
                result: json!({
                    "autoApproval": {
                        "serviceId": id,
                        "publisherId": projection.base.publisher_id,
                        "certFingerprint": projection.base.fingerprint,
                        "approvalMethod": method,
                        "auditEvent": event,
                    }
                }),
                effect: Some(Effect {
                    action: action.into(),
                    service_id: id,
                }),
            })
        }
        "awaiting_approval" => Some(reject_message(
            q,
            409,
            "awaiting_approval",
            "publisher certificate requires operator approval or --auto-approve",
        )),
        "expired" => Some(reject_message(
            q,
            409,
            "certificate_expired",
            "publisher certificate has expired",
        )),
        "revoked" => Some(reject_message(
            q,
            409,
            "publisher_revoked",
            "publisher certificate has been revoked",
        )),
        _ => None,
    }
}

/// Path helper shared by the gateway owner for explicit start auto-approval.
pub fn start_service_id(method: &str, target: &str) -> Option<String> {
    start_target(method, target).map(|(id, _)| id)
}

// Minimal bounded X.509 DER/PEM validity extraction. Only validity and fingerprint are
// used; no trust-chain validation claim is made here.
struct ParsedCertificate {
    der: Vec<u8>,
    not_before: DateTime<Utc>,
    not_after: DateTime<Utc>,
    metadata: Option<CertMetadata>,
}

#[derive(Clone, Debug, Default)]
struct CertMetadata {
    subject: String,
    issuer: String,
    serial: String,
    spki_fingerprint: String,
    eku: Vec<String>,
}

fn decode_pem(pem: &str) -> Option<Vec<u8>> {
    let mut body = String::new();
    let mut inside = false;
    for line in pem.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("-----BEGIN ") && trimmed.ends_with("-----") {
            inside = true;
            continue;
        }
        if trimmed.starts_with("-----END ") && trimmed.ends_with("-----") {
            if inside {
                break;
            }
            return None;
        }
        if inside {
            if trimmed.len() > 128 {
                return None;
            }
            body.push_str(trimmed);
        }
    }
    if !inside || body.is_empty() || body.len() > 65_536 {
        return None;
    }
    decode_base64(&body)
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn value(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let pad = chunk.iter().filter(|b| **b == b'=').count();
        if pad > 2 || (pad > 0 && chunk[3] != b'=') || (pad == 2 && chunk[2] != b'=') {
            return None;
        }
        let mut n = 0u32;
        for (index, byte) in chunk.iter().enumerate() {
            n <<= 6;
            if *byte != b'=' {
                if index >= 4 - pad {
                    return None;
                }
                n |= u32::from(value(*byte)?);
            }
        }
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

fn read_tlv(input: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = input.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let length = if first & 0x80 == 0 {
        usize::from(first)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 || count > rest.len() {
            return None;
        }
        let mut length = 0usize;
        for byte in &rest[..count] {
            length = (length << 8) | usize::from(*byte);
        }
        rest = &rest[count..];
        length
    };
    if length > rest.len() {
        return None;
    }
    Some((tag, &rest[..length], &rest[length..]))
}

fn parse_asn1_time(tag: u8, bytes: &[u8]) -> Option<DateTime<Utc>> {
    let text = std::str::from_utf8(bytes).ok()?.trim_end_matches('Z');
    let normalized = match tag {
        0x17 if text.len() == 12 => {
            let yy: u32 = text[..2].parse().ok()?;
            let year = if yy <= 49 { 2000 + yy } else { 1900 + yy };
            format!("{year}{}", &text[2..])
        }
        0x18 if text.len() == 14 => text.to_owned(),
        _ => return None,
    };
    let naive = NaiveDateTime::parse_from_str(&normalized, "%Y%m%d%H%M%S").ok()?;
    Some(DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc))
}

fn parse_der_certificate(der: &[u8]) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let (tag, body, _) = read_tlv(der)?;
    if tag != 0x30 {
        return None;
    }
    let (tag, tbs, _) = read_tlv(body)?;
    if tag != 0x30 {
        return None;
    }
    let mut cursor = tbs;
    let (first_tag, _, rest) = read_tlv(cursor)?;
    if first_tag == 0xa0 {
        cursor = rest;
    }
    // serialNumber
    let (tag, _, rest) = read_tlv(cursor)?;
    if tag != 0x02 {
        return None;
    }
    cursor = rest;
    // signature AlgorithmIdentifier
    let (tag, _, rest) = read_tlv(cursor)?;
    if tag != 0x30 {
        return None;
    }
    cursor = rest;
    // issuer Name (sequence or set)
    let (tag, _, rest) = read_tlv(cursor)?;
    if !matches!(tag, 0x30 | 0x31) {
        return None;
    }
    cursor = rest;
    // validity Sequence { Time, Time }
    let (tag, validity, _) = read_tlv(cursor)?;
    if tag != 0x30 {
        return None;
    }
    let (not_before_tag, not_before, rest) = read_tlv(validity)?;
    let (not_after_tag, not_after, _) = read_tlv(rest)?;
    Some((
        parse_asn1_time(not_before_tag, not_before)?,
        parse_asn1_time(not_after_tag, not_after)?,
    ))
}

fn der_oid(bytes: &[u8]) -> Option<String> {
    let (&first, mut rest) = bytes.split_first()?;
    let mut parts = Vec::new();
    let first_arc = u64::from(first);
    if first_arc < 40 {
        parts.push(0);
        parts.push(first_arc);
    } else if first_arc < 80 {
        parts.push(1);
        parts.push(first_arc - 40);
    } else {
        parts.push(2);
        parts.push(first_arc - 80);
    }
    while !rest.is_empty() {
        let mut value = 0u64;
        let mut count = 0;
        loop {
            let (&byte, remaining) = rest.split_first()?;
            rest = remaining;
            count += 1;
            if count > 9 {
                return None;
            }
            value = value.checked_shl(7)?.checked_add(u64::from(byte & 0x7f))?;
            if byte & 0x80 == 0 {
                break;
            }
        }
        parts.push(value);
    }
    Some(
        parts
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join("."),
    )
}

fn der_name(content: &[u8]) -> Option<String> {
    let mut rdns = Vec::new();
    let mut rest = content;
    while !rest.is_empty() {
        let (tag, set, next) = read_tlv(rest)?;
        if tag != 0x31 {
            return None;
        }
        rest = next;
        let mut attributes = Vec::new();
        let mut values = set;
        while !values.is_empty() {
            let (tag, seq, next) = read_tlv(values)?;
            if tag != 0x30 {
                return None;
            }
            values = next;
            let (oid_tag, oid_bytes, attr_rest) = read_tlv(seq)?;
            if oid_tag != 0x06 {
                return None;
            }
            let oid = der_oid(oid_bytes)?;
            let (value_tag, value_bytes, trailing) = read_tlv(attr_rest)?;
            if !trailing.is_empty() {
                return None;
            }
            let value = match value_tag {
                0x0c | 0x12 | 0x13 | 0x14 | 0x16 | 0x1a => {
                    String::from_utf8(value_bytes.to_vec()).ok()?
                }
                _ => return None,
            };
            let key = match oid.as_str() {
                "2.5.4.3" => "CN",
                "2.5.4.6" => "C",
                "2.5.4.7" => "L",
                "2.5.4.8" => "ST",
                "2.5.4.10" => "O",
                "2.5.4.11" => "OU",
                "2.5.4.5" => "serialNumber",
                _ => "OID",
            };
            attributes.push(format!("{key}={value}"));
        }
        if attributes.is_empty() {
            return None;
        }
        rdns.push(attributes.join("+"));
    }
    if rdns.is_empty() {
        return None;
    }
    Some(rdns.join(","))
}

fn parse_x509_metadata(der: &[u8]) -> Option<CertMetadata> {
    let (tag, body, _) = read_tlv(der)?;
    if tag != 0x30 {
        return None;
    }
    let (tag, tbs, _) = read_tlv(body)?;
    if tag != 0x30 {
        return None;
    }
    let mut cursor = tbs;
    let (first_tag, _, rest) = read_tlv(cursor)?;
    if first_tag == 0xa0 {
        cursor = rest;
    }
    let (tag, serial, rest) = read_tlv(cursor)?;
    if tag != 0x02 {
        return None;
    }
    let mut serial_bytes = serial;
    while serial_bytes.len() > 1 && serial_bytes[0] == 0 {
        serial_bytes = &serial_bytes[1..];
    }
    let serial_hex = serial_bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    cursor = rest;
    let (tag, _, rest) = read_tlv(cursor)?;
    if tag != 0x30 {
        return None;
    }
    let (tag, issuer, rest) = read_tlv(rest)?;
    if tag != 0x30 {
        return None;
    }
    let issuer = der_name(issuer)?;
    let (tag, validity, rest) = read_tlv(rest)?;
    if tag != 0x30 {
        return None;
    }
    let _ = read_tlv(validity)?;
    cursor = rest;
    let (tag, subject, rest) = read_tlv(cursor)?;
    if tag != 0x30 {
        return None;
    }
    let subject = der_name(subject)?;
    let spki_start = rest;
    let (tag, _, after_spki) = read_tlv(spki_start)?;
    if tag != 0x30 {
        return None;
    }
    let spki_der = &spki_start[..spki_start.len() - after_spki.len()];
    let spki_fingerprint = format!("{:x}", Sha256::digest(spki_der));
    cursor = after_spki;
    let mut eku = Vec::new();
    while !cursor.is_empty() {
        let (tag, content, rest) = read_tlv(cursor)?;
        cursor = rest;
        if tag == 0xa3 {
            let (ext_tag, extensions, trailing) = read_tlv(content)?;
            if ext_tag != 0x30 || !trailing.is_empty() {
                continue;
            }
            let mut ext_cursor = extensions;
            while !ext_cursor.is_empty() {
                let (ext_tag, ext_body, ext_rest) = read_tlv(ext_cursor)?;
                ext_cursor = ext_rest;
                if ext_tag != 0x30 {
                    continue;
                }
                let (oid_tag, oid_bytes, after_oid) = read_tlv(ext_body)?;
                if oid_tag != 0x06 {
                    continue;
                }
                let oid = der_oid(oid_bytes)?;
                let (maybe_critical_tag, _, after_critical) = read_tlv(after_oid)?;
                let value_input = if maybe_critical_tag == 0x01 {
                    after_critical
                } else {
                    after_oid
                };
                let (value_tag, value_bytes, _) = read_tlv(value_input)?;
                if value_tag != 0x04 || oid != "2.5.29.37" {
                    continue;
                }
                let (seq_tag, eku_body, _) = read_tlv(value_bytes)?;
                if seq_tag != 0x30 {
                    continue;
                }
                let mut eku_cursor = eku_body;
                while !eku_cursor.is_empty() {
                    let (oid_tag, oid_bytes, eku_rest) = read_tlv(eku_cursor)?;
                    eku_cursor = eku_rest;
                    if oid_tag != 0x06 {
                        continue;
                    }
                    if let Some(oid) = der_oid(oid_bytes)
                        && !eku.contains(&oid)
                    {
                        eku.push(oid);
                    }
                }
            }
        }
    }
    Some(CertMetadata {
        subject,
        issuer,
        serial: serial_hex,
        spki_fingerprint,
        eku,
    })
}

fn parse_pem_certificate(pem: &str) -> Option<ParsedCertificate> {
    let der = decode_pem(pem)?;
    if der.len() > MAX_CERT_BYTES {
        return None;
    }
    let (not_before, not_after) = parse_der_certificate(&der)?;
    if not_after < not_before {
        return None;
    }
    let metadata = parse_x509_metadata(&der);
    Some(ParsedCertificate {
        der,
        not_before,
        not_after,
        metadata,
    })
}

fn read_bounded_cert(path: &Path) -> Option<String> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() as usize > MAX_CERT_BYTES
        || metadata.len() == 0
    {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.len() as u64 != metadata.len() {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn scan_cert_dir(root: &Path, rows: &mut Vec<V>, count: &mut usize) {
    fn walk(dir: &Path, depth: usize, rows: &mut Vec<V>, count: &mut usize) {
        if depth > 5 || *count >= 128 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if *count >= 128 {
                break;
            }
            let path = entry.path();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                walk(&path, depth + 1, rows, count);
                continue;
            }
            if !metadata.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let kind = match name.as_str() {
                "rootca.pem" | "root-ca.pem" | "root_ca.pem" | "ca.pem" | "ca-cert.pem"
                | "root.pem" | "vault-root-ca.pem" | "tls-root-ca.pem" => "tls_root_ca",
                "mkcert.pem" | "cert.pem" | "certificate.pem" | "leaf.pem" | "server.pem"
                | "server-cert.pem" | "vault-leaf.pem" | "tls-leaf.pem" => "tls_leaf",
                _ => continue,
            };
            let Some(pem) = read_bounded_cert(&path) else {
                continue;
            };
            let Some(parsed) = parse_pem_certificate(&pem) else {
                continue;
            };
            *count += 1;
            let now = Utc::now();
            let (days, expiry_status) = expiry(parsed.not_after, now);
            let label = if kind == "tls_root_ca" {
                ("vault-tls-root", "Vault TLS Root CA")
            } else {
                ("vault-tls-leaf", "Vault TLS Leaf")
            };
            let status = if parsed.not_after <= now {
                "expired"
            } else {
                "active"
            };
            rows.push(json!({
                "id": label.0,
                "name": label.1,
                "displayName": label.1,
                "kind": kind,
                "namespace": "trust/tls",
                "fingerprint": format!("{:x}", Sha256::digest(&parsed.der)),
                "status": status,
                "validFrom": parsed.not_before.to_rfc3339_opts(SecondsFormat::Millis, true),
                "expiresAt": parsed.not_after.to_rfc3339_opts(SecondsFormat::Millis, true),
                "daysUntilExpiry": days,
                "expiryStatus": expiry_status,
                "scope": "vault/tls",
                "approvalMethod": "system",
            }));
        }
    }
    walk(root, 0, rows, count);
}

/// Bounded vault TLS certificate discovery. Only public validity/fingerprint metadata is
/// returned; private key files, paths, and raw certificate bytes are discarded.
pub fn capture_tls_certificates(workspace: &Path) -> Vec<V> {
    capture_tls_certificates_for(workspace, &workspace.join("services"))
}

pub fn capture_tls_certificates_for(workspace: &Path, services_root: &Path) -> Vec<V> {
    let candidates: Vec<PathBuf> = vec![
        workspace.join(".service-lasso/native-state/services/run/@secretsbroker"),
        workspace.join(".service-lasso/native-state/services/run/@localcert"),
        workspace.join(".service-lasso/native-state/vault-tls"),
        workspace.join(".service-lasso/vault-tls"),
        services_root.join("@secretsbroker/data"),
        services_root.join("@secretsbroker"),
        services_root.join("@localcert/data"),
        services_root.join("@localcert"),
    ];
    let mut rows = Vec::new();
    let mut count = 0;
    for root in candidates {
        if fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
            scan_cert_dir(&root, &mut rows, &mut count);
        }
    }
    rows.sort_by(|a, b| {
        a["kind"]
            .as_str()
            .cmp(&b["kind"].as_str())
            .then(a["id"].as_str().cmp(&b["id"].as_str()))
    });
    let mut seen = BTreeSet::new();
    rows.retain(|row| seen.insert(row["kind"].as_str().unwrap_or("").to_owned()));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn der_time(tag: u8, text: &str) -> Vec<u8> {
        let bytes = text.as_bytes();
        let mut out = vec![tag, bytes.len() as u8];
        out.extend_from_slice(bytes);
        out
    }
    fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        if body.len() < 128 {
            out.push(body.len() as u8);
        } else {
            out.push(0x81);
            out.push(body.len() as u8);
        }
        out.extend_from_slice(body);
        out
    }
    fn certificate_der(not_before: &str, not_after: &str) -> Vec<u8> {
        let mut tbs = Vec::new();
        tbs.extend(tlv(0xa0, &tlv(0x02, &[2])));
        tbs.extend(tlv(0x02, &[1]));
        tbs.extend(tlv(0x30, &[]));
        tbs.extend(tlv(0x30, &[]));
        let mut validity = der_time(0x17, not_before);
        validity.extend(der_time(0x17, not_after));
        tbs.extend(tlv(0x30, &validity));
        tbs.extend(tlv(0x30, &[]));
        let mut cert = tlv(0x30, &tbs);
        cert.extend(tlv(0x30, &[]));
        cert.extend(tlv(0x03, &[0]));
        tlv(0x30, &cert)
    }
    fn der_base64(der: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in der.chunks(3) {
            let b = [
                chunk[0],
                chunk.get(1).copied().unwrap_or(0),
                chunk.get(2).copied().unwrap_or(0),
            ];
            out.push(TABLE[usize::from(b[0] >> 2)] as char);
            out.push(TABLE[usize::from(((b[0] & 0x03) << 4) | (b[1] >> 4))] as char);
            if chunk.len() > 1 {
                out.push(TABLE[usize::from(((b[1] & 0x0f) << 2) | (b[2] >> 6))] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(TABLE[usize::from(b[2] & 0x3f)] as char);
            } else {
                out.push('=');
            }
        }
        out
    }
    fn pem_for(not_before: &str, not_after: &str) -> String {
        let der = certificate_der(not_before, not_after);
        format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            der_base64(&der)
        )
    }

    #[test]
    fn expiry_thresholds_are_signed_and_ordered() {
        let now = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let (days, status) = expiry(now + chrono::Duration::days(45), now);
        assert_eq!((days, status), (45, "valid"));
        let (days, status) = expiry(now + chrono::Duration::days(30), now);
        assert_eq!((days, status), (30, "expiring_soon"));
        let (days, status) = expiry(now + chrono::Duration::hours(1), now);
        assert_eq!((days, status), (0, "expiring_soon"));
        let (days, status) = expiry(now - chrono::Duration::seconds(1), now);
        assert_eq!((days, status), (-1, "expired"));
        let (days, status) = expiry(now - chrono::Duration::days(5), now);
        assert_eq!((days, status), (-5, "expired"));
    }

    #[test]
    fn pem_validity_parser_handles_utc_and_generalized_time() {
        let pem = pem_for("260101000000Z", "270101000000Z");
        let parsed = parse_pem_certificate(&pem).unwrap();
        assert_eq!(
            parsed.not_before,
            Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap()
        );
        assert_eq!(
            parsed.not_after,
            Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap()
        );
        assert!(!pem.contains("PRIVATE KEY"));
        assert!(
            parse_pem_certificate("-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----")
                .is_none()
        );
        let generalized = {
            let mut tbs = Vec::new();
            tbs.extend(tlv(0xa0, &tlv(0x02, &[2])));
            tbs.extend(tlv(0x02, &[1]));
            tbs.extend(tlv(0x30, &[]));
            tbs.extend(tlv(0x30, &[]));
            let mut validity = der_time(0x18, "20260101000000Z");
            validity.extend(der_time(0x18, "20270101000000Z"));
            tbs.extend(tlv(0x30, &validity));
            let mut cert = tlv(0x30, &tbs);
            cert.extend(tlv(0x30, &[]));
            cert.extend(tlv(0x03, &[0]));
            let der = tlv(0x30, &cert);
            format!(
                "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
                der_base64(&der)
            )
        };
        assert_eq!(
            parse_pem_certificate(&generalized).unwrap().not_after,
            Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap()
        );
    }

    #[test]
    fn tls_capture_reads_public_metadata_only_and_ignores_keys() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(".service-lasso/native-state/vault-tls");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("rootCA.pem"),
            pem_for("260101000000Z", "270101000000Z"),
        )
        .unwrap();
        fs::write(
            dir.join("mkcert.pem"),
            pem_for("260101000000Z", "260701000000Z"),
        )
        .unwrap();
        fs::write(dir.join("rootCA-key.pem"), "PRIVATE KEY MATERIAL").unwrap();
        let rows = capture_tls_certificates(root.path());
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter()
                .all(|row| row["kind"] == "tls_root_ca" || row["kind"] == "tls_leaf")
        );
        let text = serde_json::to_string(&rows).unwrap();
        assert!(!text.contains("PRIVATE") && !text.contains("pem"));
    }
}
