use lasso_native::action_payload::resolve;
use serde_json::json;
#[test]
fn mixed_payload_overrides_reference_and_records_only_declared_inline_fields() {
    let policy = json!({"inline":true,"references":true,"allowMixed":true,"recordInlineFields":["label"],"schema":{"type":"object","required":["n"],"additionalProperties":false,"properties":{"n":{"type":"integer"},"label":{"type":"string"},"secret":{"type":"string"}}}});
    let inline = json!({"n":2,"label":"fixture","secret":"PRIVATE_FIXTURE"});
    let reference = json!({"n":1});
    let resolved = resolve(Some(&policy), Some(&inline), Some(("fixture", &reference))).unwrap();
    assert_eq!(
        resolved.value,
        json!({"n":2,"label":"fixture","secret":"PRIVATE_FIXTURE"})
    );
    assert_eq!(
        resolved.metadata,
        json!({"source":"mixed","referenceId":"fixture","inline":{"label":"fixture"}})
    );
    assert!(!resolved.metadata.to_string().contains("PRIVATE_FIXTURE"));
}
#[test]
fn payload_policy_and_schema_denials_do_not_include_input_material() {
    let private = json!({"secret":"PRIVATE_FIXTURE"});
    for (policy, reference) in [
        (json!({}), None),
        (json!({"references":true}), None),
        (
            json!({"inline":true,"schema":{"type":"object","additionalProperties":false}}),
            None,
        ),
        (json!({"inline":true,"schema":{"type":"array"}}), None),
        (
            json!({"inline":true,"references":true}),
            Some(("fixture", &private)),
        ),
    ] {
        let error = resolve(Some(&policy), Some(&private), reference)
            .err()
            .unwrap()
            .to_string();
        assert!(!error.contains("PRIVATE_FIXTURE"));
    }
    assert!(resolve(Some(&json!({"required":true})), None, None).is_err());
    assert!(resolve(None, Some(&private), None).is_err());
    assert_eq!(
        resolve(None, None, None).unwrap().metadata["source"],
        "none"
    );
}
#[test]
fn reference_identity_bounds_and_nested_schema_are_enforced() {
    let policy = json!({"references":true,"schema":{"type":"object","properties":{"nested":{"type":"object","required":["n"],"properties":{"n":{"type":["integer","null"]}}}}}});
    for id in ["", "../fixture", "/fixture", "..", ".", "a\\b"] {
        assert!(resolve(Some(&policy), None, Some((id, &json!({})))).is_err());
    }
    assert!(
        resolve(
            Some(&policy),
            None,
            Some(("valid", &json!({"nested":{"n":null}})))
        )
        .is_ok()
    );
    assert!(
        resolve(
            Some(&policy),
            None,
            Some(("valid", &json!({"nested":{"n":1.5}})))
        )
        .is_err()
    );
    assert!(resolve(Some(&policy), None, Some(("valid", &json!({"nested":{}})))).is_err());
    assert!(
        resolve(
            Some(&json!({"references":true})),
            None,
            Some(("valid", &json!({"x":"a".repeat(65536)})))
        )
        .is_err()
    );
}
#[test]
fn missing_payload_still_validates_entire_policy_and_unused_schema() {
    for policy in [
        json!({"required":"yes"}),
        json!({"unsupported":true}),
        json!({"inline":null}),
        json!({"recordInlineFields":[7]}),
        json!({"schema":{"properties":{"unused":{"type":"mystery"}}}}),
        json!({"schema":{"required":[7]}}),
    ] {
        assert!(resolve(Some(&policy), None, None).is_err());
    }
}
#[test]
fn payload_depth_is_bounded_with_or_without_a_matching_schema() {
    let mut nested = json!(0);
    for _ in 0..18 {
        nested = json!([nested]);
    }
    let value = json!({"nested":nested});
    for policy in [
        json!({"inline":true}),
        json!({"inline":true,"schema":{"type":"object"}}),
    ] {
        assert!(resolve(Some(&policy), Some(&value), None).is_err());
    }
    assert!(
        resolve(
            Some(&json!({"references":true})),
            None,
            Some(("fixture", &value))
        )
        .is_err()
    );
}
