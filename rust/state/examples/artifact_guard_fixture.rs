//! Controlled lifetime-only fixture; not an execution/authentication adapter.
use lasso_state::{ArtifactGuard, ArtifactProfile, ArtifactRetirement};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.first().map(String::as_str) {
        Some("create") if args.len() == 3 => {
            let root = Path::new(&args[1]);
            let parent = cap_std::fs::Dir::open_ambient_dir(root, cap_std::ambient_authority())?;
            let profile = ArtifactProfile::create(
                &parent,
                &root.join("slot"),
                "slot",
                &"1".repeat(64),
                &"2".repeat(64),
            )?;
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut output = options.open(&args[2])?;
            output.write_all(profile.encoded()?.as_bytes())?;
            output.sync_all()?;
            println!(
                "{}",
                serde_json::json!({"created":true,"selectionAuthorized":false})
            );
        }
        Some("hold" | "gap" | "retire") if args.len() == 3 => {
            let bytes = fs::read(&args[1])?;
            if bytes.len() > 8192 {
                return Err("bounded profile required".into());
            }
            let profile: ArtifactProfile =
                serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
            if args[0] == "retire" {
                let mut retire = ArtifactRetirement::acquire(profile)?;
                retire.mark_retired()?;
                println!("{}", serde_json::json!({"retired":true}));
                return Ok(());
            }
            if args[0] == "gap" {
                println!("{}", serde_json::json!({"created":true}));
                io::stdout().flush()?;
                let mut line = String::new();
                io::stdin().read_line(&mut line)?;
            }
            let mut guard = ArtifactGuard::acquire(profile)?;
            fs::write(&args[2], b"guarded effect")?;
            println!("{}", serde_json::json!({"held":true,"tag":guard.tag()?}));
            io::stdout().flush()?;
            let mut line = String::new();
            io::stdin().read_line(&mut line)?;
            guard.check()?;
        }
        Some("env") if args.len() == 1 => {
            let held = ArtifactGuard::from_env()?;
            println!("{}", serde_json::json!({"held":held.is_some()}));
        }
        _ => return Err("invalid fixture arguments".into()),
    }
    Ok(())
}
