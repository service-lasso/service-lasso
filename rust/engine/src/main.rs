use lasso_engine_prototype::{Request, server};
use std::io::{self, Read};
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let mut input = String::new();
    let supervised = args.get(1).is_some_and(|s| s == "supervised");
    let generation = if supervised {
        let value = args
            .get(3)
            .ok_or("supervised requires a positive u64 generation")?;
        if args.len() != 4 || value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
            return Err("supervised requires SNAPSHOT and a positive u64 generation".into());
        }
        Some(
            value
                .parse::<u64>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or("Invalid generation")?,
        )
    } else {
        None
    };
    if supervised || args.get(1).is_some_and(|s| s == "serve") {
        let file = args
            .get(2)
            .ok_or("serve requires an explicit sanitized snapshot file")?;
        let mut f = std::fs::File::open(file)?;
        f.by_ref().take(4_194_305).read_to_string(&mut input)?;
    } else if args.len() == 1 || args.get(1).is_some_and(|s| s == "plan") {
        io::stdin().take(4_194_305).read_to_string(&mut input)?;
    } else {
        return Err("Use plan, serve SNAPSHOT_FILE, or supervised SNAPSHOT_FILE GENERATION".into());
    }
    if input.len() > 4_194_304 {
        return Err("Snapshot exceeds 4 MiB".into());
    }
    let request: Request = serde_json::from_str(&input)?;
    request.validate()?;
    if let Some(generation) = generation {
        server::serve_supervised(request, generation)?;
    } else if args.get(1).is_some_and(|s| s == "serve") {
        server::serve(request)?;
    } else {
        println!("{}", request.plan());
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("Prototype rejected input or startup: {e}");
        std::process::exit(1)
    }
}
