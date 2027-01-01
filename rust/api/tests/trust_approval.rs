use chrono::{Duration, SecondsFormat, Utc};
use lasso_api::trust::TrustState;
use lasso_api::{Query, Role};
use serde_json::{Value as V, json};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(1);

fn request_id() -> String {
    format!("trust-test-{:016x}", COUNTER.fetch_add(1, Ordering::SeqCst))
}

fn stamp(days: i64) -> String {
    (Utc::now() + Duration::days(days)).to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn fingerprint(seed: &str) -> String {
    format!(
        "{:064x}",
        seed.as_bytes()
            .iter()
            .fold(1u64, |a, b| a.wrapping_mul(131).wrapping_add(*b as u64))
    )
}

fn service(id: &str, publisher: &str, expires_days: i64) -> V {
    json!({
        "id": id,
        "name": id,
        "lifecycle": {"installed": true, "configured": false, "running": false, "healthy": null},
        "trust": {
            "publisherId": publisher,
            "name": format!("{publisher} certificate"),
            "displayName": format!("{publisher} Publisher"),
            "keyId": format!("{publisher}-key"),
            "certFingerprint": fingerprint(publisher),
            "validFrom": stamp(-365),
            "expiresAt": stamp(expires_days),
            "scope": "publisher",
        }
    })
}

fn query(role: Role, method: &str, target: &str, body: V, services: Vec<V>) -> Query {
    Query {
        epoch: 1,
        revision: 7,
        request_id: request_id(),
        role,
        method: method.into(),
        target: target.into(),
        body,
        services,
        audit: vec![],
        digest: "a".repeat(64),
        binding: "trust-test-binding".into(),
    }
}

fn row_for<'a>(rows: &'a [V], key: &str, value: &str) -> &'a V {
    rows.iter()
        .find(|row| row[key] == value)
        .unwrap_or_else(|| panic!("missing row {key}={value}"))
}

#[test]
fn positive_awaiting_auto_approve_transitions_and_audit_event_allow_start() {
    let mut state = TrustState::default();
    let services = vec![service("svc", "publisher-a", 90)];

    let listed = state
        .decide(&query(
            Role::Admin,
            "GET",
            "/api/v1/trust/services",
            V::Null,
            services.clone(),
        ))
        .unwrap();
    assert_eq!(listed.status, 200);
    let row = row_for(
        listed.result["services"].as_array().unwrap(),
        "serviceId",
        "svc",
    );
    assert_eq!(row["approvalStatus"], "awaiting_approval");
    assert_eq!(row["publisherId"], "publisher-a");
    assert_eq!(row["keyId"], "publisher-a-key");
    assert_eq!(row["certFingerprint"], fingerprint("publisher-a"));
    assert_eq!(row["allowInsecureExecution"], false);
    assert_eq!(row["allowInsecureUpdates"], false);
    assert!(row["insecureWarning"].is_null());
    let mut keys: Vec<_> = row.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        vec![
            "allowInsecureExecution",
            "allowInsecureUpdates",
            "approvalStatus",
            "certExpiresAt",
            "certExpiryStatus",
            "certFingerprint",
            "insecureWarning",
            "keyId",
            "publisherId",
            "serviceId",
        ]
    );

    let refused = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/services/svc/start",
            json!({"confirm": true}),
            services.clone(),
        ))
        .unwrap();
    assert_eq!(refused.status, 409);
    assert_eq!(refused.result["error"], "awaiting_approval");
    assert_eq!(refused.result["code"], "awaiting_approval");
    assert_eq!(
        refused.result["message"],
        "publisher certificate requires operator approval or --auto-approve"
    );
    assert!(refused.effect.is_none());

    let auto = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/services/svc/start",
            json!({"confirm": true, "autoApprove": true}),
            services.clone(),
        ))
        .unwrap();
    assert_eq!(auto.status, 200);
    assert_eq!(auto.effect.as_ref().unwrap().action, "start");
    assert_eq!(
        auto.result["autoApproval"]["approvalMethod"],
        "auto_approved"
    );
    assert_eq!(
        auto.result["autoApproval"]["auditEvent"]["action"],
        "trust.publisher.auto_approved"
    );

    let listed = state
        .decide(&query(
            Role::Observer,
            "GET",
            "/api/v1/trust/services",
            V::Null,
            services.clone(),
        ))
        .unwrap();
    assert_eq!(listed.status, 200);
    let row = row_for(
        listed.result["services"].as_array().unwrap(),
        "serviceId",
        "svc",
    );
    assert_eq!(row["approvalStatus"], "approved");

    let certs = state
        .decide(&query(
            Role::AuditReader,
            "GET",
            "/api/v1/trust/certificates",
            V::Null,
            services.clone(),
        ))
        .unwrap();
    assert_eq!(certs.status, 200);
    let cert = row_for(
        certs.result["certificates"].as_array().unwrap(),
        "id",
        "publisher-a",
    );
    assert_eq!(cert["kind"], "publisher");
    assert_eq!(cert["namespace"], "trust/publishers");
    assert_eq!(cert["approvalMethod"], "auto_approved");
    assert_eq!(cert["status"], "active");
    assert_eq!(cert["expiryStatus"], "valid");
    assert!(cert["daysUntilExpiry"].as_i64().unwrap() > 30);

    let allowed = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/services/svc/start",
            json!({"confirm": true}),
            services,
        ))
        .unwrap();
    assert_eq!(allowed.status, 200);
    assert_eq!(allowed.effect.as_ref().unwrap().action, "start");
    assert!(state.audit_events().iter().any(|event| {
        event["action"] == "trust.publisher.auto_approved" && event["serviceId"] == "svc"
    }));
}

#[test]
fn positive_certificates_include_publisher_and_tls_rows_with_expiry_accuracy() {
    let mut state = TrustState::default();
    let services = vec![service("svc", "publisher-a", 45)];
    let body = json!({
        "trustSource": {
            "certificates": [
                {
                    "id": "vault-tls-root",
                    "name": "Vault TLS Root CA",
                    "displayName": "Vault TLS Root CA",
                    "kind": "tls_root_ca",
                    "fingerprint": "11".repeat(32),
                    "status": "active",
                    "validFrom": stamp(-30),
                    "expiresAt": stamp(10),
                    "scope": "vault/tls",
                    "approvalMethod": "system"
                },
                {
                    "id": "vault-tls-leaf",
                    "name": "Vault TLS Leaf",
                    "displayName": "Vault TLS Leaf",
                    "kind": "tls_leaf",
                    "fingerprint": "22".repeat(32),
                    "status": "active",
                    "validFrom": stamp(-30),
                    "expiresAt": stamp(-5),
                    "scope": "vault/tls",
                    "approvalMethod": "system"
                }
            ]
        }
    });
    let decision = state
        .decide(&query(
            Role::RuntimeAdmin,
            "GET",
            "/api/v1/trust/certificates",
            body,
            services,
        ))
        .unwrap();
    assert_eq!(decision.status, 200);
    let rows = decision.result["certificates"].as_array().unwrap();
    let publisher = row_for(rows, "id", "publisher-a");
    assert_eq!(publisher["kind"], "publisher");
    assert_eq!(publisher["namespace"], "trust/publishers");
    assert_eq!(publisher["status"], "active");
    assert_eq!(publisher["expiryStatus"], "valid");
    assert!(publisher["daysUntilExpiry"].as_i64().unwrap() > 30);
    assert!(
        publisher["expiresAt"].as_str().unwrap() == stamp(45)
            || publisher["daysUntilExpiry"].as_i64().unwrap() >= 44
    );

    let root = row_for(rows, "id", "vault-tls-root");
    assert_eq!(root["kind"], "tls_root_ca");
    assert_eq!(root["namespace"], "trust/tls");
    assert_eq!(root["status"], "active");
    assert_eq!(root["expiryStatus"], "expiring_soon");
    let root_days = root["daysUntilExpiry"].as_i64().unwrap();
    assert!((0..=30).contains(&root_days), "{root_days}");

    let leaf = row_for(rows, "id", "vault-tls-leaf");
    assert_eq!(leaf["kind"], "tls_leaf");
    assert_eq!(leaf["namespace"], "trust/tls");
    assert_eq!(leaf["status"], "expired");
    assert_eq!(leaf["expiryStatus"], "expired");
    assert!(leaf["daysUntilExpiry"].as_i64().unwrap() < 0);

    for row in rows {
        let mut keys: Vec<_> = row.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            vec![
                "approvalMethod",
                "daysUntilExpiry",
                "displayName",
                "expiresAt",
                "expiryStatus",
                "fingerprint",
                "id",
                "kind",
                "name",
                "namespace",
                "scope",
                "status",
                "validFrom",
            ]
        );
    }
}

#[test]
fn positive_operator_approve_revoke_and_insecure_endpoints_work() {
    let mut state = TrustState::default();
    let services = vec![
        service("svc-a", "publisher-a", 90),
        service("svc-b", "publisher-b", 90),
    ];

    let approved = state
        .decide(&query(
            Role::Lifecycle,
            "POST",
            "/api/v1/trust/services/svc-a/approve",
            json!({"approvalMethod": "operator", "reason": "reviewed"}),
            services.clone(),
        ))
        .unwrap();
    assert_eq!(approved.status, 200);
    assert_eq!(approved.result["service"]["approvalStatus"], "approved");
    assert_eq!(approved.result["approvalMethod"], "operator");
    assert_eq!(
        approved.result["auditEvent"]["action"],
        "trust.publisher.approved"
    );
    assert_eq!(approved.result["auditEvent"]["reason"], "reviewed");

    let revoked = state
        .decide(&query(
            Role::RuntimeAdmin,
            "POST",
            "/api/v1/trust/publishers/publisher-a/revoke",
            json!({"reason": "compromised"}),
            services.clone(),
        ))
        .unwrap();
    assert_eq!(revoked.status, 200);
    assert_eq!(revoked.result["revoked"], true);
    assert_eq!(
        revoked.result["auditEvent"]["action"],
        "trust.publisher.revoked"
    );
    let rows = revoked.result["services"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["serviceId"], "svc-a");
    assert_eq!(rows[0]["approvalStatus"], "revoked");

    let listed = state
        .decide(&query(
            Role::Updates,
            "GET",
            "/api/v1/trust/services",
            V::Null,
            services.clone(),
        ))
        .unwrap();
    let row = row_for(
        listed.result["services"].as_array().unwrap(),
        "serviceId",
        "svc-a",
    );
    assert_eq!(row["approvalStatus"], "revoked");

    let insecure = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/v1/trust/services/svc-a/insecure",
            json!({"allowInsecureExecution": true, "allowInsecureUpdates": true, "reason": "local fixture"}),
            services.clone(),
        ))
        .unwrap();
    assert_eq!(insecure.status, 200);
    assert_eq!(
        insecure.result["service"]["approvalStatus"],
        "insecure_override"
    );
    assert_eq!(insecure.result["service"]["allowInsecureExecution"], true);
    assert_eq!(insecure.result["service"]["allowInsecureUpdates"], true);
    assert!(insecure.result["service"]["insecureWarning"].is_string());
    assert_eq!(
        insecure.result["auditEvent"]["action"],
        "trust.service.insecure_updated"
    );
    let start_a = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/services/svc-a/start",
            json!({"confirm": true}),
            services.clone(),
        ))
        .unwrap();
    assert_eq!(start_a.status, 200);

    let listed = state
        .decide(&query(
            Role::Admin,
            "GET",
            "/api/v1/trust/services",
            V::Null,
            services.clone(),
        ))
        .unwrap();
    let rows = listed.result["services"].as_array().unwrap();
    let row_b = row_for(rows, "serviceId", "svc-b");
    assert_eq!(row_b["approvalStatus"], "awaiting_approval");
    assert_eq!(row_b["allowInsecureExecution"], false);
    assert_eq!(row_b["allowInsecureUpdates"], false);
    let start_b = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/services/svc-b/start",
            json!({"confirm": true}),
            services,
        ))
        .unwrap();
    assert_eq!(start_b.status, 409);
    assert_eq!(start_b.result["code"], "awaiting_approval");
}

#[test]
fn negative_expired_and_revoked_certs_cannot_be_auto_approved() {
    let mut state = TrustState::default();
    let expired = vec![service("old", "publisher-old", -5)];
    let approve = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/v1/trust/services/old/approve",
            json!({"approvalMethod": "auto_approved"}),
            expired.clone(),
        ))
        .unwrap();
    assert_eq!(approve.status, 409);
    assert_eq!(approve.result["error"], "certificate_expired");
    let start = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/services/old/start",
            json!({"confirm": true, "autoApprove": true}),
            expired.clone(),
        ))
        .unwrap();
    assert_eq!(start.status, 409);
    assert_eq!(start.result["error"], "certificate_expired");
    let listed = state
        .decide(&query(
            Role::Admin,
            "GET",
            "/api/v1/trust/services",
            V::Null,
            expired,
        ))
        .unwrap();
    assert_eq!(listed.result["services"][0]["approvalStatus"], "expired");

    let revoked_services = vec![service("rev", "publisher-rev", 90)];
    let revoke = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/v1/trust/publishers/publisher-rev/revoke",
            V::Null,
            revoked_services.clone(),
        ))
        .unwrap();
    assert_eq!(revoke.status, 200);
    let approve = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/v1/trust/services/rev/approve",
            json!({"approvalMethod": "auto_approved"}),
            revoked_services.clone(),
        ))
        .unwrap();
    assert_eq!(approve.status, 409);
    assert_eq!(approve.result["error"], "publisher_revoked");
    let start = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/services/rev/start",
            json!({"confirm": true, "autoApprove": true}),
            revoked_services,
        ))
        .unwrap();
    assert_eq!(start.status, 409);
    assert_eq!(start.result["error"], "publisher_revoked");
}

#[test]
fn negative_anonymous_unauthenticated_and_roles_are_denied() {
    let services = vec![service("svc", "publisher-a", 90)];
    let mut state = TrustState::default();
    for (method, target, body) in [
        ("GET", "/api/v1/trust/certificates", V::Null),
        ("GET", "/api/v1/trust/services", V::Null),
        (
            "POST",
            "/api/v1/trust/services/svc/approve",
            json!({"approvalMethod": "operator"}),
        ),
        (
            "POST",
            "/api/v1/trust/publishers/publisher-a/revoke",
            V::Null,
        ),
        (
            "POST",
            "/api/v1/trust/services/svc/insecure",
            json!({"allowInsecureExecution": true, "reason": "x"}),
        ),
    ] {
        let decision = state
            .decide(&query(
                Role::Anonymous,
                method,
                target,
                body,
                services.clone(),
            ))
            .unwrap();
        assert_eq!(decision.status, 401, "{method} {target}");
        assert_eq!(decision.result["error"], "authentication_required");
    }

    for role in [Role::McpReader, Role::LogReader, Role::Configuration] {
        let decision = state
            .decide(&query(
                role,
                "GET",
                "/api/v1/trust/certificates",
                V::Null,
                services.clone(),
            ))
            .unwrap();
        assert_eq!(decision.status, 403);
        assert_eq!(decision.result["error"], "permission_denied");
    }
    for role in [Role::Observer, Role::Updates, Role::AuditReader] {
        let decision = state
            .decide(&query(
                role,
                "POST",
                "/api/v1/trust/services/svc/approve",
                json!({"approvalMethod": "operator"}),
                services.clone(),
            ))
            .unwrap();
        assert_eq!(decision.status, 403);
        assert_eq!(decision.result["error"], "permission_denied");
    }
    for role in [Role::Lifecycle, Role::Observer, Role::Updates] {
        let decision = state
            .decide(&query(
                role,
                "POST",
                "/api/v1/trust/publishers/publisher-a/revoke",
                V::Null,
                services.clone(),
            ))
            .unwrap();
        assert_eq!(decision.status, 403);
        let decision = state
            .decide(&query(
                role,
                "POST",
                "/api/v1/trust/services/svc/insecure",
                json!({"allowInsecureExecution": true, "reason": "x"}),
                services.clone(),
            ))
            .unwrap();
        assert_eq!(decision.status, 403);
    }
}

#[test]
fn negative_invalid_ids_bodies_and_unknown_fields_return_400() {
    let services = vec![service("svc", "publisher-a", 90)];
    let mut state = TrustState::default();
    for (method, target, body) in [
        (
            "POST",
            "/api/v1/trust/services/bad%2Fid/approve",
            json!({"approvalMethod": "operator"}),
        ),
        (
            "POST",
            "/api/v1/trust/services/missing/approve",
            json!({"approvalMethod": "operator"}),
        ),
        (
            "POST",
            "/api/v1/trust/services/svc/approve",
            json!({"approvalMethod": "weird"}),
        ),
        (
            "POST",
            "/api/v1/trust/services/svc/approve",
            json!({"approvalMethod": "operator", "extra": true}),
        ),
        (
            "POST",
            "/api/v1/trust/services/svc/approve",
            json!({"approvalMethod": "operator", "reason": 4}),
        ),
        ("POST", "/api/v1/trust/publishers/missing/revoke", V::Null),
        (
            "POST",
            "/api/v1/trust/publishers/publisher-a/revoke",
            json!({"extra": true}),
        ),
        (
            "POST",
            "/api/v1/trust/services/missing/insecure",
            json!({"allowInsecureExecution": true, "reason": "x"}),
        ),
        (
            "POST",
            "/api/v1/trust/services/svc/insecure",
            json!({"allowInsecureExecution": true}),
        ),
        (
            "POST",
            "/api/v1/trust/services/svc/insecure",
            json!({"allowInsecureExecution": true, "reason": "   "}),
        ),
        (
            "POST",
            "/api/v1/trust/services/svc/insecure",
            json!({"allowInsecureExecution": "yes", "reason": "x"}),
        ),
        (
            "POST",
            "/api/v1/trust/services/svc/insecure",
            json!({"reason": "x"}),
        ),
        (
            "POST",
            "/api/v1/trust/services/svc/insecure",
            json!({"allowInsecureExecution": true, "reason": "x", "extra": false}),
        ),
        (
            "POST",
            "/api/v1/trust/services/svc/approve?x=1",
            json!({"approvalMethod": "operator"}),
        ),
    ] {
        let decision = state
            .decide(&query(Role::Admin, method, target, body, services.clone()))
            .unwrap();
        assert_eq!(decision.status, 400, "{method} {target}");
    }
    let invalid_path = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/v1/trust/services/%00/approve",
            json!({"approvalMethod": "operator"}),
            services,
        ))
        .unwrap();
    assert_eq!(invalid_path.status, 400);
}

#[test]
fn positive_x509_code_signing_metadata_is_surfaced_on_trust_endpoints() {
    let mut state = TrustState::default();
    let services = vec![json!({
        "id": "xsvc",
        "name": "xsvc",
        "lifecycle": {"installed": true, "configured": false, "running": false, "healthy": null},
        "trust": {
            "publisherId": "xpub",
            "name": "X Publisher",
            "displayName": "X Publisher",
            "keyId": "x-key-1",
            "certKind": "x509_code_signing",
            "certFingerprint": fingerprint("x509-leaf"),
            "spkiFingerprint": fingerprint("x509-spki"),
            "subject": "CN=X Publisher Code Signing,O=Example",
            "issuer": "CN=Example Intermediate CA,O=Example",
            "serial": "03",
            "eku": ["1.3.6.1.5.5.7.3.3", "codeSigning"],
            "validFrom": stamp(-30),
            "expiresAt": stamp(45),
            "scope": "publisher",
            "approvalMethod": "operator"
        }
    })];

    let certificates = state
        .decide(&query(
            Role::Admin,
            "GET",
            "/api/v1/trust/certificates",
            V::Null,
            services.clone(),
        ))
        .unwrap();
    assert_eq!(certificates.status, 200);
    let cert = row_for(
        certificates.result["certificates"].as_array().unwrap(),
        "id",
        "xpub",
    );
    assert_eq!(cert["certKind"], "x509_code_signing");
    assert_eq!(cert["subject"], "CN=X Publisher Code Signing,O=Example");
    assert_eq!(cert["issuer"], "CN=Example Intermediate CA,O=Example");
    assert_eq!(cert["serial"], "03");
    assert_eq!(cert["spkiFingerprint"], fingerprint("x509-spki"));
    assert_eq!(cert["fingerprint"], fingerprint("x509-leaf"));
    assert!(
        cert["eku"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "codeSigning")
    );
    assert_eq!(cert["expiryStatus"], "valid");
    assert!(cert["daysUntilExpiry"].as_i64().unwrap() > 30);
    assert!(cert["expiresAt"].is_string());

    let listed = state
        .decide(&query(
            Role::Admin,
            "GET",
            "/api/v1/trust/services",
            V::Null,
            services,
        ))
        .unwrap();
    assert_eq!(listed.status, 200);
    let svc = &listed.result["services"][0];
    assert_eq!(svc["certKind"], "x509_code_signing");
    assert_eq!(svc["subject"], "CN=X Publisher Code Signing,O=Example");
    assert_eq!(svc["issuer"], "CN=Example Intermediate CA,O=Example");
    assert_eq!(svc["serial"], "03");
    assert_eq!(svc["spkiFingerprint"], fingerprint("x509-spki"));
    assert_eq!(svc["fingerprint"], fingerprint("x509-leaf"));
    assert_eq!(svc["expiryStatus"], "valid");
    assert!(svc["daysUntilExpiry"].as_i64().unwrap() > 30);
    assert!(
        svc["eku"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "codeSigning")
    );
}

#[test]
fn positive_x509_trust_source_publisher_rows_include_metadata() {
    let mut state = TrustState::default();
    let body = json!({
        "trustSource": {
            "publishers": [{
                "id": "xpub",
                "name": "X Publisher",
                "displayName": "X Publisher",
                "kind": "publisher",
                "certKind": "x509_code_signing",
                "subject": "CN=X Publisher Code Signing",
                "issuer": "CN=Root CA",
                "serial": "0a0b",
                "eku": ["codeSigning"],
                "spkiFingerprint": fingerprint("spki-x"),
                "fingerprint": fingerprint("cert-x"),
                "status": "active",
                "validFrom": stamp(-10),
                "expiresAt": stamp(20),
                "scope": "publisher",
                "approvalMethod": "operator"
            }]
        }
    });
    let decision = state
        .decide(&query(
            Role::Admin,
            "GET",
            "/api/v1/trust/certificates",
            body,
            vec![],
        ))
        .unwrap();
    assert_eq!(decision.status, 200);
    let cert = row_for(
        decision.result["certificates"].as_array().unwrap(),
        "id",
        "xpub",
    );
    assert_eq!(cert["certKind"], "x509_code_signing");
    assert_eq!(cert["subject"], "CN=X Publisher Code Signing");
    assert_eq!(cert["issuer"], "CN=Root CA");
    assert_eq!(cert["serial"], "0a0b");
    assert_eq!(cert["spkiFingerprint"], fingerprint("spki-x"));
    assert_eq!(cert["expiryStatus"], "expiring_soon");
}

#[test]
fn approval_does_not_follow_changed_inventory_identity() {
    let original = service("svc", "publisher-a", 90);
    let mut state = TrustState::default();
    let decide = |state: &mut TrustState, method: &str, target: &str, services: Vec<V>| {
        state
            .decide(&query(Role::Admin, method, target, json!({}), services))
            .unwrap()
    };
    assert_eq!(
        decide(
            &mut state,
            "POST",
            "/api/v1/trust/services/svc/approve",
            vec![original.clone()]
        )
        .status,
        200
    );
    let unchanged = decide(
        &mut state,
        "GET",
        "/api/v1/trust/services",
        vec![original.clone()],
    );
    assert_eq!(
        unchanged.result["services"][0]["approvalStatus"],
        "approved"
    );
    let mut replaced = original.clone();
    replaced["trust"]["certFingerprint"] = json!(fingerprint("replacement"));
    let changed = decide(
        &mut state,
        "GET",
        "/api/v1/trust/services",
        vec![replaced.clone()],
    );
    assert_eq!(
        changed.result["services"][0]["approvalStatus"],
        "awaiting_approval"
    );
    assert_eq!(
        decide(
            &mut state,
            "POST",
            "/api/v1/trust/services/svc/approve",
            vec![replaced.clone()]
        )
        .status,
        200
    );
    let reapproved = decide(&mut state, "GET", "/api/v1/trust/services", vec![replaced]);
    assert_eq!(
        reapproved.result["services"][0]["approvalStatus"],
        "approved"
    );
    let different = decide(
        &mut state,
        "GET",
        "/api/v1/trust/services",
        vec![service("svc", "publisher-b", 90)],
    );
    assert_eq!(
        different.result["services"][0]["approvalStatus"],
        "awaiting_approval"
    );
}

#[test]
fn auto_approval_is_bound_to_exact_inventory_identity() {
    let original = service("svc", "publisher-a", 90);
    let mut state = TrustState::default();
    let started = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/services/svc/start",
            json!({"confirm":true,"autoApprove":true}),
            vec![original.clone()],
        ))
        .unwrap();
    assert_eq!(started.status, 200);
    let same = state
        .decide(&query(
            Role::Admin,
            "GET",
            "/api/v1/trust/services",
            V::Null,
            vec![original.clone()],
        ))
        .unwrap();
    assert_eq!(same.result["services"][0]["approvalStatus"], "approved");
    let mut changed = original;
    changed["trust"]["certFingerprint"] = json!(fingerprint("changed"));
    let replaced = state
        .decide(&query(
            Role::Admin,
            "GET",
            "/api/v1/trust/services",
            V::Null,
            vec![changed],
        ))
        .unwrap();
    assert_eq!(
        replaced.result["services"][0]["approvalStatus"],
        "awaiting_approval"
    );
}

#[test]
fn legacy_unbound_state_cannot_authorize_a_certificate() {
    let mut state: TrustState = serde_json::from_value(json!({"publishers":{"publisher-a":{"approved":"operator"}}, "services":{"svc":{"approved":"operator"}}})).unwrap();
    let result = state
        .decide(&query(
            Role::Admin,
            "GET",
            "/api/v1/trust/services",
            V::Null,
            vec![service("svc", "publisher-a", 90)],
        ))
        .unwrap();
    assert_eq!(
        result.result["services"][0]["approvalStatus"],
        "awaiting_approval"
    );
}

#[test]
fn inventory_approval_labels_do_not_bypass_identity_binding() {
    let mut state = TrustState::default();
    let original = service("svc", "publisher-a", 90);
    let approved = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/v1/trust/services/svc/approve",
            json!({}),
            vec![original.clone()],
        ))
        .unwrap();
    assert_eq!(approved.status, 200);
    let mut changed = original;
    changed["trust"]["certFingerprint"] = json!(fingerprint("replacement"));
    changed["trust"]["approvalStatus"] = json!("approved");
    changed["trust"]["approvalMethod"] = json!("operator");
    let result = state
        .decide(&query(
            Role::Admin,
            "GET",
            "/api/v1/trust/services",
            V::Null,
            vec![changed],
        ))
        .unwrap();
    assert_eq!(
        result.result["services"][0]["approvalStatus"],
        "awaiting_approval"
    );
}

#[test]
fn prepare_and_startup_auto_approvals_are_identity_bound() {
    let original = service("svc", "publisher-a", 90);
    for startup in [false, true] {
        let mut state = TrustState::default();
        if startup {
            assert_eq!(
                state.auto_approve_pending(std::slice::from_ref(&original), "startup"),
                1
            );
        } else {
            let mut q = query(
                Role::Admin,
                "POST",
                "/api/services/svc/start",
                json!({"confirm": true, "autoApprove": true}),
                vec![original.clone()],
            );
            assert!(
                state
                    .prepare_start(
                        &mut q,
                        "svc",
                        &json!({"confirm": true, "autoApprove": true})
                    )
                    .unwrap()
                    .is_some()
            );
        }
        let mut changed = original.clone();
        changed["trust"]["certFingerprint"] = json!(fingerprint("changed"));
        let result = state
            .decide(&query(
                Role::Admin,
                "GET",
                "/api/v1/trust/services",
                V::Null,
                vec![changed],
            ))
            .unwrap();
        assert_eq!(
            result.result["services"][0]["approvalStatus"],
            "awaiting_approval"
        );
    }
}

#[test]
fn missing_identity_cannot_report_or_record_successful_approval() {
    let mut row = service("svc", "publisher-a", 90);
    row["trust"]
        .as_object_mut()
        .unwrap()
        .remove("certFingerprint");
    let mut state = TrustState::default();
    let before = state.audit_events().len();
    let manual = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/v1/trust/services/svc/approve",
            json!({}),
            vec![row.clone()],
        ))
        .unwrap();
    assert_eq!(manual.status, 409);
    assert_eq!(manual.result["error"], "publisher_identity_unavailable");
    let auto = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/services/svc/start",
            json!({"confirm":true,"autoApprove":true}),
            vec![row.clone()],
        ))
        .unwrap();
    assert_eq!(auto.status, 409);
    assert_eq!(state.auto_approve_pending(&[row], "startup"), 0);
    assert_eq!(state.audit_events().len(), before);
}

#[test]
fn owner_document_roundtrip_preserves_explicit_identity_and_audit_shapes() {
    let original = service("svc-a", "publisher-a", 90);
    let other = service("svc-b", "publisher-b", 90);
    let services = vec![original.clone(), other.clone()];
    let mut state = TrustState::default();
    let approved = state
        .decide(&query(
            Role::Admin,
            "POST",
            "/api/v1/trust/services/svc-a/approve",
            json!({"reason":""}),
            services.clone(),
        ))
        .unwrap();
    assert_eq!(approved.status, 200);
    let document = state.document().unwrap();
    let mut restored = TrustState::from_document(Some(document)).unwrap();
    let get = |state: &mut TrustState, row: V| {
        state
            .decide(&query(
                Role::Admin,
                "GET",
                "/api/v1/trust/services",
                V::Null,
                vec![row],
            ))
            .unwrap()
            .result["services"][0]["approvalStatus"]
            .clone()
    };
    assert_eq!(get(&mut restored, original.clone()), "approved");
    let mut changed = original.clone();
    changed["trust"]["certFingerprint"] = json!(fingerprint("different"));
    assert_eq!(get(&mut restored, changed), "awaiting_approval");
    assert_eq!(
        get(&mut restored, service("svc-a", "different-publisher", 90)),
        "awaiting_approval"
    );
    assert_eq!(
        restored.auto_approve_pending(&[other], "startup-auto-approve"),
        1
    );
    assert_eq!(
        restored
            .decide(&query(
                Role::Admin,
                "POST",
                "/api/v1/trust/publishers/publisher-a/revoke",
                json!({"reason":"reviewed"}),
                services.clone()
            ))
            .unwrap()
            .status,
        200
    );
    assert_eq!(
        restored
            .decide(&query(
                Role::Admin,
                "POST",
                "/api/v1/trust/services/svc-a/insecure",
                json!({"allowInsecureExecution":true,"reason":"fixture"}),
                services
            ))
            .unwrap()
            .status,
        200
    );
    let record = restored.document().unwrap();
    let audit = record["state"]["audit"].as_array().unwrap();
    for action in [
        "trust.publisher.approved",
        "trust.publisher.auto_approved",
        "trust.publisher.revoked",
        "trust.service.insecure_updated",
    ] {
        assert!(audit.iter().any(|row| row["action"] == action));
    }
    assert_eq!(TrustState::from_document(Some(record)).unwrap(), restored);
}

#[test]
fn owner_document_rejects_malformed_bounds_and_keeps_legacy_unbound() {
    let empty = TrustState::default().document().unwrap();
    assert_eq!(
        TrustState::from_document(None).unwrap(),
        TrustState::default()
    );
    let mut bad = Vec::new();
    let mut value = empty.clone();
    value["schema"] = json!("unknown");
    bad.push(value);
    let mut value = empty.clone();
    value["extra"] = json!(true);
    bad.push(value);
    let mut value = empty.clone();
    value["state"].as_object_mut().unwrap().remove("audit");
    bad.push(value);
    let mut value = empty.clone();
    value["state"]["publishers"] = json!([]);
    bad.push(value);
    let mut value = empty.clone();
    value["state"]["publishers"]["x"] = json!({"approved":"operator","unknown":true});
    bad.push(value);
    let mut value = empty.clone();
    value["state"]["publishers"]["x"] =
        json!({"approved":"operator","fingerprint":"x".repeat(513)});
    bad.push(value);
    let mut value = empty.clone();
    let mut many = serde_json::Map::new();
    for index in 0..2049 {
        many.insert(format!("publisher-{index}"), json!({}));
    }
    value["state"]["publishers"] = V::Object(many);
    bad.push(value);
    let mut value = empty.clone();
    value["state"]["audit"] = json!([{}]);
    bad.push(value);
    let mut value = empty.clone();
    value["state"]["audit"] = json!(vec![json!({}); 257]);
    bad.push(value);
    let mut value = empty.clone();
    value["state"]["services"] = json!({"x":{"insecure_reason":"x".repeat(128*1024)}});
    bad.push(value);
    for value in bad {
        assert!(TrustState::from_document(Some(value)).is_err());
    }
    let mut legacy = empty;
    legacy["state"]["publishers"]["publisher-a"] = json!({"approved":"operator"});
    legacy["state"]["services"]["svc-a"] = json!({"approved":"operator"});
    let mut restored = TrustState::from_document(Some(legacy)).unwrap();
    let listed = restored
        .decide(&query(
            Role::Admin,
            "GET",
            "/api/v1/trust/services",
            V::Null,
            vec![service("svc-a", "publisher-a", 90)],
        ))
        .unwrap();
    assert_eq!(
        listed.result["services"][0]["approvalStatus"],
        "awaiting_approval"
    );
}
