use lasso_engine_prototype::{Request, server};
use std::io::{self, Read};
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let mut input = String::new();
    if args.get(1).is_some_and(|s| s == "serve") {
        let file = args
            .get(2)
            .ok_or("serve requires an explicit sanitized snapshot file")?;
        let mut f = std::fs::File::open(file)?;
        f.by_ref().take(4_194_305).read_to_string(&mut input)?;
    } else if args.len() == 1 || args.get(1).is_some_and(|s| s == "plan") {
        io::stdin().take(4_194_305).read_to_string(&mut input)?;
    } else {
        return Err("Use plan or serve SNAPSHOT_FILE".into());
    }
    if input.len() > 4_194_304 {
        return Err("Snapshot exceeds 4 MiB".into());
    }
    let request: Request = serde_json::from_str(&input)?;
    request.validate()?;
    if args.get(1).is_some_and(|s| s == "serve") {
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
