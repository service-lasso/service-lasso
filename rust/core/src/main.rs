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
                inv.lock()?
            };
            println!("{v}");
            Ok(())
        }
        _ => bail!("expected plan SERVICES or lock SERVICES"),
    }
}
