//! Disposable-workspace proof driver; never selects a default/live workspace.
use lasso_state::{Change, WORKSPACE_POLICIES, Workspace};
use std::io::{self, Write};
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() < 3 {
        return Err(
            "usage: state-fixture ABSOLUTE_DISPOSABLE_ROOT hold|commit|inspect|broker-presence [phase]".into(),
        );
    }
    if args[2] == "create" {
        drop(lasso_state::create_private_workspace(&args[1])?);
        return Ok(());
    }
    let mut workspace = Workspace::open(&args[1])?;
    match args[2].as_str() {
        "hold" => wait(),
        "commit" | "commit-fenced" => {
            let generation = workspace.generation()?;
            let changes = vec![Change::put("service", serde_json::json!({"value": "new"}))];
            let observe = |phase| {
                if args
                    .get(3)
                    .is_some_and(|wanted| wanted == &format!("{phase:?}"))
                {
                    wait();
                }
            };
            if args[2] == "commit" && args.get(3).is_some_and(|wanted| wanted == "ReceiptStaged") {
                workspace.commit_observed_receipt_staged(generation, changes, wait)?;
            } else if args[2] == "commit-fenced" {
                workspace.commit_observed_with_minimum_reader(generation, changes, 2, observe)?;
            } else {
                workspace.commit_observed(generation, changes, observe)?;
            }
        }
        "broker-presence" => println!(
            "{}",
            serde_json::to_string(&workspace.broker_runtime_presence()?)?
        ),
        "inspect" => {
            let inspections: Vec<_> = WORKSPACE_POLICIES
                .iter()
                .map(|policy| format!("{:?}", workspace.inspect(policy).classification))
                .collect();
            println!("{}", serde_json::to_string(&inspections)?);
        }
        _ => return Err("unknown operation".into()),
    }
    Ok(())
}
fn wait() {
    println!("READY");
    io::stdout().flush().unwrap();
    // Parent kills this real process. No graceful Drop/unlock or unwinding.
    loop {
        std::thread::park();
    }
}
