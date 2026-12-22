use anyhow::{Result, bail};
use lasso_native::manifest::Inventory;
use std::path::Path;
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some(mode @ ("plan" | "lock")) if args.len() == 3 => {
            let inv = Inventory::load(Path::new(&args[2]))?;
            let v = if mode == "plan" {
                inv.verify_lock()?;
                inv.graph.plan()
            } else {
                let mut output = inv.lock()?;
                output["generatedAt"] = chrono::Utc::now()
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                    .into();
                output
            };
            println!("{v}");
            Ok(())
        }
        Some("supervise") if args.len() == 5 => {
            lasso_native::driver::serve(lasso_native::runtime::Runtime::open(
                Path::new(&args[2]),
                Path::new(&args[3]),
                Path::new(&args[4]),
            )?)
        }
        _ => bail!(
            "expected plan SERVICES or lock SERVICES or supervise WORKSPACE SERVICES CUSTODIAN"
        ),
    }
}
