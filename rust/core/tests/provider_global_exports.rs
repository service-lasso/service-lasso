#[path = "../src/provider_exports.rs"]
mod provider_exports;
use serde_json::json;
use std::collections::BTreeMap;
#[test]
fn resolved_paths_endpoint_identity_and_literal_data_have_no_ambient_input() {
    let frame = BTreeMap::from([
        ("SERVICE_ROOT".into(), "/owned/root with spaces".into()),
        ("endpoint.web.port".into(), "43101".into()),
        (
            "DECLARED".into(),
            "literal ; $(no-command) | quote\" and ü".into(),
        ),
    ]);
    let result=provider_exports::compile(&json!({"globalenv":{"ROOT":"${SERVICE_ROOT}/data","PORT":"${endpoint.web.port}","DATA":"${DECLARED}","EMPTY":""}}),&frame).unwrap().into_values();
    assert_eq!(result["ROOT"], "/owned/root with spaces/data");
    assert_eq!(result["PORT"], "43101");
    assert_eq!(result["DATA"], frame["DECLARED"]);
    assert_eq!(result["EMPTY"], "");
    assert!(
        provider_exports::compile(&json!({"globalenv":{"HOME":"${HOME}"}}), &BTreeMap::new())
            .is_err()
    );
    assert!(
        provider_exports::compile(&json!({}), &BTreeMap::new())
            .unwrap()
            .into_values()
            .is_empty()
    );
}
#[test]
fn malformed_unresolved_broker_and_case_ambiguous_inputs_return_no_partial_exports() {
    for manifest in [
        json!([]),
        json!({"globalenv":[]}),
        json!({"globalenv":{"A":1}}),
        json!({"globalenv":{"BAD-NAME":"x"}}),
        json!({"globalenv":{"A":"ok","Z":"${MISSING}"}}),
        json!({"globalenv":{"A":"${sample.API_TOKEN}"}}),
        json!({"globalenv":{"A":"${endpoint.web.port"}}),
        json!({"globalenv":{"Path":"x","PATH":"y"}}),
        json!({"globalenv":{"A":"secret\u{0}"}}),
        json!({"globalenv":{"A":"literal"},"broker":{}}),
    ] {
        assert!(provider_exports::compile(&manifest, &BTreeMap::new()).is_err());
    }
    for frame in [
        BTreeMap::from([("A".into(), "${A}".into())]),
        BTreeMap::from([("A".into(), "${B}".into()), ("B".into(), "${A}".into())]),
        BTreeMap::from([("Path".into(), "x".into()), ("PATH".into(), "y".into())]),
    ] {
        assert!(provider_exports::compile(&json!({"globalenv":{"X":"${A}"}}), &frame).is_err());
    }
}
#[test]
fn input_output_and_frame_budgets_bound_expansion() {
    assert!(
        provider_exports::compile(
            &json!({"globalenv":{"A":"x".repeat(32769)}}),
            &BTreeMap::new()
        )
        .is_err()
    );
    let frame = BTreeMap::from([("BIG".into(), "x".repeat(32768))]);
    assert!(provider_exports::compile(&json!({"globalenv":{"A":"${BIG}${BIG}"}}), &frame).is_err());
    let declarations = (0..9)
        .map(|n| (format!("KEY{n}"), json!("${BIG}")))
        .collect::<serde_json::Map<_, _>>();
    assert!(provider_exports::compile(&json!({"globalenv":declarations}), &frame).is_err());
    let aggregate = (0..9)
        .map(|n| (format!("KEY{n}"), "x".repeat(32768)))
        .collect();
    assert!(provider_exports::compile(&json!({"globalenv":{}}), &aggregate).is_err());
    let frame = (0..257)
        .map(|n| (format!("KEY{n}"), String::new()))
        .collect();
    assert!(provider_exports::compile(&json!({"globalenv":{}}), &frame).is_err());
}
