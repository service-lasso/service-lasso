//! Explicit disposable State-reader proof. No runtime/configuration effect.
use lasso_state::{Change, Workspace, create_private_workspace};
use serde_json::json;
use std::io::{self, Write};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 4 || !std::path::Path::new(&args[1]).is_absolute() {
        return Err("expected absolute fresh root, create|later, phase".into());
    }
    if args[2] == "later" {
        let mut ws = Workspace::open_existing_development_reconciliation(&args[1])?;
        ws.commit(
            ws.generation()?,
            vec![Change::put("unrelated", json!(true))],
        )?;
        println!("{}", ws.snapshot()?.minimum_reader_version());
        return Ok(());
    }
    if args[2] != "create" {
        return Err("unknown operation".into());
    }
    let mut ws = create_private_workspace(&args[1])?;
    ws.commit_observed_with_minimum_reader(0, vec![], 2, |_| {})?;
    ws.enter_development_reconciliation()?;
    ws.commit_observed_with_minimum_reader(
        1,
        vec![Change::put(
            "reconciliation-fence-proof",
            json!({"effect":false}),
        )],
        3,
        |phase| {
            if args[3] == format!("{phase:?}") {
                println!("READY");
                io::stdout().flush().expect("flush proof marker");
                loop {
                    std::thread::park();
                }
            }
        },
    )?;
    println!("{}", ws.snapshot()?.minimum_reader_version());
    Ok(())
}
