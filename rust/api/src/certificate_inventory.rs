//! Read-only local certificate validity. No PEM, subject or paths in replies.
use chrono::{SecondsFormat, Utc};
use lasso_api::{Decision, Query, Role};
use lasso_native::runtime::Runtime;
use lasso_state::CertificateKind;
use serde_json::{Value as V, json};

fn inspect(bytes: &[u8], now: i64) -> Option<(&'static str, i64, &'static str)> {
    let pem;
    let der = if bytes.first() == Some(&0x30) {
        bytes
    } else {
        if !bytes.starts_with(b"-----BEGIN CERTIFICATE-----") {
            return None;
        }
        let (tail, parsed) = x509_parser::pem::parse_x509_pem(bytes).ok()?;
        if parsed.label != "CERTIFICATE" || !tail.iter().all(u8::is_ascii_whitespace) {
            return None;
        }
        pem = parsed;
        &pem.contents
    };
    let (tail, cert) = x509_parser::parse_x509_certificate(der).ok()?;
    if !tail.is_empty() {
        return None;
    }
    let algorithm = match cert
        .public_key()
        .algorithm
        .algorithm
        .to_id_string()
        .as_str()
    {
        "1.2.840.113549.1.1.1" => "RSA",
        "1.2.840.10045.2.1" => "ECDSA",
        _ => "other",
    };
    let validity = cert.validity();
    let start = validity.not_before.timestamp().checked_mul(1000)?;
    let end = validity.not_after.timestamp().checked_mul(1000)?;
    let (status, days) = classify(now, start, end)?;
    Some((status, days, algorithm))
}
fn classify(now: i64, start: i64, end: i64) -> Option<(&'static str, i64)> {
    if start >= end {
        return None;
    }
    let days = end.checked_sub(now)?.max(0).checked_add(86_399_999)? / 86_400_000;
    let status = if now < start {
        "pending"
    } else if now >= end {
        "expired"
    } else if days <= 30 {
        "expiring"
    } else {
        "valid"
    };
    Some((status, days))
}
pub fn read(rt: &Runtime, q: &Query, d: &Decision) -> (u16, V) {
    if q.method != "GET"
        || !matches!(q.role, Role::Admin | Role::Observer)
        || d.status != 200
        || d.effect.is_some()
        || d.result != json!({"certificateInventory":true})
    {
        return (403, json!({"error":"permission_denied"}));
    }
    if q.target != "/api/operator/v2/certificates" {
        return (400, json!({"error":"invalid_request"}));
    }
    let now = Utc::now();
    let mut rows = Vec::new();
    if rt.inventory.services.contains_key("@localcert") {
        let provider = rt.certificate_provider().ok();
        for (kind, source) in [
            ("leaf", CertificateKind::Leaf),
            ("authority", CertificateKind::Authority),
        ] {
            let row = provider.as_ref().and_then(|root| {
                source
                    .inspect(root, |bytes| inspect(bytes, now.timestamp_millis()))
                    .ok()
            });
            rows.push(match row {
                Some((status, days, algorithm)) => {
                    json!({"kind":kind,"status":status,"days":days,"algorithm":algorithm})
                }
                None => json!({"kind":kind,"status":"unavailable","days":null,"algorithm":null}),
            });
        }
    }
    (
        200,
        json!({"contractVersion":"service-lasso-operator.v2","requestId":q.request_id,
         "generatedAt":now.to_rfc3339_opts(SecondsFormat::Millis,true),"data":{"rows":rows}}),
    )
}
#[test]
fn expiry_boundaries() {
    let end = 31 * 86_400_000i64;
    for (now, status, days) in [
        (-1, "pending", 32),
        (0, "valid", 31),
        (86_399_999, "valid", 31),
        (86_400_000, "expiring", 30),
        (end - 1, "expiring", 1),
        (end, "expired", 0),
    ] {
        assert_eq!(classify(now, 0, end), Some((status, days)));
    }
    assert_eq!(classify(0, 1, 1), None);
}
