fn verify() -> Result<(), Box<dyn std::error::Error>> {
    let origin = std::env::var("RESTART_TEST_ORIGIN")?;
    let token = std::env::var("RESTART_TEST_ADMIN")?;
    let client = lasso_core::Client::new(&origin, &token)?;
    client.connect()?;
    let _plan = client.preview("api", lasso_core::LifecycleAction::Restart)?;
    println!("{}", r#"{"restartPreview":true,"executeCalled":false}"#);
    Ok(())
}
fn main() {
    if verify().is_err() {
        eprintln!("Restart preview qualification failed");
        std::process::exit(1);
    }
}
