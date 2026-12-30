//! Test-only candidate: mark actual process start and hold before readiness.
use std::{fs::OpenOptions, io::Write, thread, time::Duration};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let marker = std::env::current_exe()?
        .parent()
        .ok_or("missing version directory")?
        .join("held-trial.marker");
    let mut output = OpenOptions::new().write(true).create_new(true).open(marker)?;
    writeln!(output, "{}", std::process::id())?;
    output.sync_all()?;
    loop {
        thread::sleep(Duration::from_secs(1));
    }
}
