//! Actual process interface for marked generated Linux roots only; never installed.
#[cfg(target_os = "linux")]
#[path = "release_reader/qualification.rs"]
mod qualification;
#[cfg(target_os = "linux")]
fn run() -> anyhow::Result<u8> {
    use anyhow::ensure;
    use std::io::Write;
    let mut argv = Vec::new();
    let mut total = 0usize;
    for value in std::env::args_os().skip(1) {
        ensure!(argv.len() < 64, "release argv limit");
        let value = value
            .into_string()
            .map_err(|_| anyhow::anyhow!("UTF-8 argv required"))?;
        total += value.len();
        ensure!(value.len() <= 4096 && total <= 65536, "release argv limit");
        argv.push(value);
    }
    let held = qualification::capture(&argv)?;
    held.verify()?;
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(held.rendered.stdout.as_bytes())?;
    stdout.flush()?;
    Ok(held.rendered.command_exit)
}
fn main() -> std::process::ExitCode {
    use std::io::Write;
    #[cfg(target_os = "linux")]
    if let Ok(exit) = run() {
        return std::process::ExitCode::from(exit);
    }
    let _ = std::io::stderr().write_all(b"generated release verification unavailable\n");
    std::process::ExitCode::from(2)
}
