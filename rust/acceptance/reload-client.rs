//! Exact pinned TUI client exercised against the isolated reload fixture.
use lasso_core::{Client, LifecycleAction};
use std::{env, error::Error, time::{Duration, Instant}};
fn main() -> Result<(), Box<dyn Error>> {
    let client = Client::new(&env::var("RELOAD_TEST_ORIGIN")?, &env::var("RELOAD_TEST_TOKEN")?)?;
    let plan = client.preview(&env::var("RELOAD_TEST_SERVICE")?, LifecycleAction::Reload)?;
    let phrase = plan.phrase().to_owned();
    let mut receipt = client.execute(plan, &phrase)?;
    let deadline = Instant::now() + Duration::from_secs(20);
    while !receipt.terminal() {
        if Instant::now() >= deadline { return Err(std::io::Error::other("reload did not settle").into()); }
        std::thread::sleep(Duration::from_millis(30));
        receipt = client.operation(&receipt)?;
    }
    if receipt.status() != "succeeded" { return Err(std::io::Error::other("reload failed").into()); }
    println!("typed reload succeeded");
    Ok(())
}
