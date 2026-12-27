//! Compile against the selected real lasso-core TUI client for this fixture.
use lasso_core::Client;
use std::env;
fn main() {
    let client = Client::new(
        &env::var("FIXTURE_URL").unwrap(),
        &env::var("FIXTURE_OBSERVER").unwrap(),
    )
    .unwrap();
    let rows = client.certificates().unwrap();
    assert_eq!(rows.len(), 2);
    for (row, (name, state, days, algorithm)) in rows.iter().zip([
        ("Local TLS", "expiring", "14 days", "RSA"),
        ("Local authority", "valid", "90 days", "ECDSA"),
    ]) {
        assert_eq!(row.name, name);
        assert_eq!(row.state, state);
        assert_eq!(row.summary, days);
        assert!(
            row.fields
                .iter()
                .any(|(k, v)| k == "Algorithm" && v == algorithm)
        );
    }
    println!("verified {}", env::var("FIXTURE_CHALLENGE").unwrap());
}
