//! Read generated observations through the production TUI client.
use lasso_core::Client;
use std::env;
fn main() {
    let client = Client::new(
        &env::var("FIXTURE_URL").unwrap(),
        &env::var("FIXTURE_OBSERVER").unwrap(),
    )
    .unwrap();
    let rows = client
        .http_history(&["web".into(), "other".into()])
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].service_id, "web");
    assert_eq!(rows[0].last_passed, env::var("EXPECTED").unwrap() == "true");
    assert!(rows[0].last_ms >= 10);
    assert!(rows[0].buckets[29].is_some());
    println!("verified {}", env::var("FIXTURE_CHALLENGE").unwrap());
}
