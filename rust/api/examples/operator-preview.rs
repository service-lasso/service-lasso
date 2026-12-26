//! Closed fixture for comparing effect names with the reference projection.
fn main() {
    let mut args = std::env::args().skip(1);
    let action = args.next().unwrap();
    let id = args.next().unwrap();
    assert!(args.next().is_none());
    println!(
        "{}",
        serde_json::json!(lasso_api::operator::preview_effect(&action, &id))
    );
}
