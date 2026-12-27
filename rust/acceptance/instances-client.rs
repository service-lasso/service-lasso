//! Qualification-only generated consumer of the immutable public TUI SDK.
use lasso_core::{Client, Collection};
use serde_json::json;
use std::{env, error::Error};

fn run() -> Result<(), Box<dyn Error>> {
    let client = Client::new(
        &env::var("FLEET_TEST_ORIGIN")?,
        &env::var("FLEET_TEST_ADMIN_TOKEN")?,
    )?;
    client.connect()?;
    let records = client.records(Collection::Instances)?;
    let rows = records
        .iter()
        .map(|row| {
            json!({
                "id":row.id,"serviceId":row.service,"name":row.name,"state":row.state,
                "summary":row.summary,"fields":row.fields
            })
        })
        .collect::<Vec<_>>();
    println!(
        "{}",
        json!({"explorer":"instances","count":rows.len(),"rows":rows,
        "projectionOnly":true,"effectsVerified":false,"connectionSelected":false})
    );
    Ok(())
}

fn main() {
    if run().is_err() {
        eprintln!("instance client unavailable");
        std::process::exit(2);
    }
}
