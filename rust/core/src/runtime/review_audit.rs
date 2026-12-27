//! Closed action vocabulary for committed operator reviews. Never an authorization check.
pub const RECORD: &str = "operator.action.record";
pub const DEFER: &str = "operator.action.defer";
pub const ACKNOWLEDGE: &str = "operator.action.acknowledge";
pub const READ: &str = "operator.inbox.mark_read";
pub const VISIBILITY: &str = "operator.inbox.set_visibility";

/// Name and outcome only. Readers must still reconstruct and verify the entire event.
pub fn committed(action: &str, outcome: &str) -> bool {
    outcome == "success" && matches!(action, RECORD | DEFER | ACKNOWLEDGE | READ | VISIBILITY)
}

#[test]
fn review_actions_are_success_only_and_closed() {
    for action in [
        "operator.action.record",
        "operator.action.defer",
        "operator.action.acknowledge",
        "operator.inbox.mark_read",
        "operator.inbox.set_visibility",
    ] {
        assert!(committed(action, "success"));
        for invalid in ["failure", "denied", "", "SUCCESS", "skipped"] {
            assert!(!committed(action, invalid));
        }
        assert!(!committed(&format!("{action}.private"), "success"));
    }
    for other in [
        "operator.inbox.unread",
        "operator.action.execute",
        "start",
        "",
    ] {
        assert!(!committed(other, "success"));
    }
}
