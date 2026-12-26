use action_requests::{Request, Source};
use lasso_api::action_requests;
#[test]
fn reference_request_fields_stay_distinct_and_actor_is_untrusted() {
    let request=Request::parse(br#"{"source":"scheduler","workflowId":" fixture ","scheduleId":"hour","stepId":"write","parentActionId":"backup","params":{"x":1},"payload":{"x":2},"payloadRef":"fixture","actor":{"id":"forged"},"confirm":true}"#).unwrap();
    assert_eq!(request.source, Source::Scheduler);
    assert_eq!(request.workflow_id.as_deref(), Some("fixture"));
    assert_eq!(request.schedule_id.as_deref(), Some("hour"));
    assert_eq!(request.step_id.as_deref(), Some("write"));
    assert_eq!(request.parent_action_id.as_deref(), Some("backup"));
    assert_eq!(request.params["x"], 1);
    assert_eq!(request.payload.unwrap()["x"], 2);
    assert_eq!(request.payload_ref.as_deref(), Some("fixture"));
    assert!(request.confirmed);
    let empty = Request::parse(b"{}").unwrap();
    assert_eq!(empty.source, Source::Manual);
    assert!(!empty.confirmed);
}
#[test]
fn malformed_unbounded_or_unknown_request_fails_without_echoing_material() {
    for bytes in [
        br#"{"payload":"PRIVATE_FIXTURE"}"#.as_slice(),
        br#"{"params":[]}"#,
        br#"{"confirm":"true"}"#,
        br#"{"command":"PRIVATE_FIXTURE"}"#,
        br#"{"source":"external"}"#,
        br#"{"workflowId":" "}"#,
        br#"{"params":null}"#,
        br#"{"payload":null}"#,
        br#"{"confirm":null}"#,
        br#"{"confirm":true,"confirm":false}"#,
    ] {
        let error = Request::parse(bytes).err().unwrap();
        assert_eq!(error.to_string(), "invalid_body");
    }
    assert!(Request::parse(&vec![b' '; 65_537]).is_err());
}

#[test]
fn duplicate_nested_values_and_unsafe_metadata_are_rejected() {
    for raw in [
        r#"{"params":{"key":1,"key":2}}"#,
        r#"{"payload":{"key":1,"key":2}}"#,
        r#"{"actor":{"id":"first","id":"second"}}"#,
        r#"{"workflowId":"line\nbreak"}"#,
    ] {
        assert_eq!(
            Request::parse(raw.as_bytes()).err().unwrap().to_string(),
            "invalid_body"
        );
    }
    assert!(
        Request::parse(
            serde_json::json!({"workflowId":"x".repeat(513)})
                .to_string()
                .as_bytes()
        )
        .is_err()
    );
    assert_eq!(
        Request::parse(br#"{"source":null,"workflowId":null}"#)
            .unwrap()
            .source,
        Source::Manual
    );
}
