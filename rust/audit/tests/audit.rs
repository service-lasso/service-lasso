use lasso_audit::{AuditError, MAX_BYTES, plan_append, verify_jsonl};
use serde_json::{Value, json};
fn event(id: &str) -> Value {
    json!({"id":id,"timestamp":"2026-12-23T01:02:03.004Z","source":"native-runtime","action":"service.start","actor":"native-owner","serviceId":"@service/test","outcome":"success","statusCode":200,"summary":"Started service","reason":null,"correlationId":"operation-1","relatedRevisionId":null,"chainId":"runtime","metadata":{"attempt":1,"services":["@service/test"],"ready":true,"note":null}})
}
#[test]
fn r5_chain_replay_and_contradiction() {
    let first = plan_append("", event("one")).unwrap();
    let bytes = first.line.unwrap();
    assert_eq!(verify_jsonl(&bytes).unwrap(), vec![first.event.clone()]);
    assert!(plan_append(&bytes, event("one")).unwrap().line.is_none());
    let mut contradictory = event("one");
    contradictory["outcome"] = "failure".into();
    assert_eq!(
        plan_append(&bytes, contradictory).unwrap_err(),
        AuditError::Conflict
    );
    let next = plan_append(bytes.trim_end(), event("two")).unwrap();
    assert_eq!(
        verify_jsonl(&format!("{}{}", bytes.trim_end(), next.line.unwrap()))
            .unwrap()
            .len(),
        2
    );
}
#[test]
fn r5_rejects_corruption_before_replay() {
    let bytes = plan_append("", event("one")).unwrap().line.unwrap();
    for bad in [
        bytes.replace("Started service", "Modified"),
        bytes.replace("\"sequence\":1", "\"sequence\":2"),
        format!("{bytes}{{invalid\n"),
        format!("{bytes}{bytes}"),
        bytes.replace("\"id\":\"one\"", "\"id\":\"one\",\"id\":\"one\""),
    ] {
        assert!(plan_append(&bad, event("one")).is_err());
    }
    let mut different = event("two");
    different["chainId"] = "service:other".into();
    assert_eq!(
        plan_append(&bytes, different).unwrap_err(),
        AuditError::Chain
    );
}
#[test]
fn r5_rejects_unsupported_metadata_without_diagnostic_material() {
    for meta in [
        json!({"secret":"sensitive"}),
        json!({"nested":{"PrivateKey":"sensitive"}}),
        json!({"CamelCase":1}),
        json!({"é":1}),
        json!({"value":0.5}),
        json!({"value":9007199254740992_u64}),
        json!({"value":-0.0}),
    ] {
        let mut e = event("one");
        e["metadata"] = meta;
        let error = plan_append("", e).unwrap_err();
        assert_eq!(error, AuditError::Unsupported);
        assert!(!error.to_string().contains("sensitive"));
    }
    let mut e = event("one");
    e["unknown"] = "raw/path".into();
    assert_eq!(plan_append("", e).unwrap_err(), AuditError::Unsupported);
    assert_eq!(
        verify_jsonl(&" ".repeat(MAX_BYTES + 1)).unwrap_err(),
        AuditError::Bounds
    );
}
#[test]
fn r5_128_lifecycle_records() {
    let mut bytes = String::new();
    for i in 0..128 {
        bytes.push_str(
            &plan_append(&bytes, event(&format!("lifecycle-{i}")))
                .unwrap()
                .line
                .unwrap(),
        );
    }
    assert_eq!(verify_jsonl(&bytes).unwrap().len(), 128);
    assert!(
        plan_append(&bytes, event("lifecycle-127"))
            .unwrap()
            .line
            .is_none()
    );
}

#[test]
fn r5_rejects_non_json_padding_and_bounds_raw_lines() {
    let bytes = plan_append("", event("one")).unwrap().line.unwrap();
    let nel = format!("\u{0085}{bytes}");
    assert_eq!(verify_jsonl(&nel).unwrap_err(), AuditError::Json);
    assert_eq!(
        plan_append(&nel, event("one")).unwrap_err(),
        AuditError::Json
    );
    let oversized = " ".repeat(lasso_audit::MAX_LINE_BYTES + 1);
    assert_eq!(verify_jsonl(&oversized).unwrap_err(), AuditError::Bounds);
    assert_eq!(
        verify_jsonl(&format!("{oversized}{bytes}")).unwrap_err(),
        AuditError::Bounds
    );
    assert_eq!(verify_jsonl(&format!(" \t\r{bytes}")).unwrap().len(), 1);
}

#[test]
fn previous_shapes_do_not_expand_native_append_or_verify() {
    use sha2::{Digest, Sha256};
    for (metadata, valid) in [
        (json!({"runId":"r","runStatus":"success"}), true),
        (
            json!({"clientAddress":"local","forceSso":false,"method":"local"}),
            true,
        ),
        (
            json!({"clientId":"c","action":"a","targetIds":["demo"],"targetCount":1}),
            true,
        ),
        (
            json!({"clientId":"c","action":"a","operationId":"op","cancellationSupported":true,"targetIds":[],"targetCount":0}),
            true,
        ),
        (
            json!({"runId":"r","runStatus":"success","newField":true}),
            false,
        ),
        (json!({"runId":{"nested":"x"},"runStatus":"success"}), false),
        (
            json!({"clientId":"c","action":"a","targetIds":["demo"],"targetCount":0}),
            false,
        ),
    ] {
        let mut row = event("previous");
        row["metadata"] = metadata;
        assert!(plan_append("", row.clone()).is_err());
        row["sequence"] = json!(1);
        row["previousHash"] = Value::Null;
        let hash = format!("{:x}", Sha256::digest(serde_json::to_vec(&row).unwrap()));
        row["eventHash"] = json!(hash);
        row["chainStatus"] = json!("verified");
        let text = row.to_string();
        assert!(verify_jsonl(&text).is_err());
        assert_eq!(
            lasso_audit::verify_protected_reference(&text).is_ok(),
            valid
        );
    }
}
