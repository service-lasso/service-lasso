//! Qualification-only canonical argv. Facts arrive on stdin, never ambient sources.
#[cfg(target_os = "linux")]
#[path = "../src/readiness_adapter.rs"]
mod readiness_adapter;
#[cfg(target_os = "linux")]
use std::io::{Read, Write};
#[cfg(target_os = "linux")]
fn run() -> std::process::ExitCode {
    let words = std::env::args().skip(1).collect::<Vec<_>>();
    let Ok(args) = readiness_adapter::parse(&words) else {
        eprintln!("readiness options invalid");
        return std::process::ExitCode::from(1);
    };
    let result = (|| -> anyhow::Result<(Vec<u8>, bool)> {
        let mut input = Vec::new();
        std::io::stdin()
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut input)?;
        anyhow::ensure!(input.len() <= 4 * 1024 * 1024, "readiness input bound");
        let facts = serde_json::from_value(lasso_state::decode_bounded_json(&input)?)?;
        let result = readiness_adapter::project(&args, facts)?;
        Ok((
            readiness_adapter::render(&result, args.json)?,
            result["ok"] == true,
        ))
    })();
    match result {
        Ok((bytes, ok)) => {
            if std::io::stdout()
                .lock()
                .write_all(&bytes)
                .and_then(|_| std::io::stdout().flush())
                .is_err()
            {
                return std::process::ExitCode::from(2);
            }
            if ok {
                std::process::ExitCode::SUCCESS
            } else {
                std::process::ExitCode::from(1)
            }
        }
        Err(_) => {
            eprintln!("readiness observations unavailable");
            std::process::ExitCode::from(2)
        }
    }
}

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    {
        run()
    }
    #[cfg(not(target_os = "linux"))]
    {
        eprintln!("readiness observations unavailable");
        std::process::ExitCode::from(2)
    }
}
