//! Acquire the exact catalog Echo TUI in an unused cache for the Linux PTY trial.
use lasso_catalog::{Catalog, Host, Installer, resolve};
use std::path::Path;
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let cache = std::env::args_os().nth(1).ok_or("cache required")?;
    let cache = Path::new(&cache);
    if !cfg!(all(target_os = "linux", target_arch = "x86_64"))
        || !cache.is_absolute()
        || cache.try_exists()?
    {
        return Err("new Linux x64 trial cache required".into());
    }
    let catalog = Catalog::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services"))?;
    let mut entries = catalog.entries.iter().filter(|m| m["id"] == "echo-tui");
    let row = entries.next().ok_or("missing catalog service")?;
    let mut selected = resolve(row, &Host::current())?;
    let pin = "1ef3c0e61e7450d3eadfbbb62e87ecd50693b964b82e304fae014ce93425b078";
    if entries.next().is_some()
        || selected.repo != "service-lasso/lasso-echoservice"
        || selected.tag != "2026.10.28-75d046b"
        || selected.asset_name != "echo-service-linux.tar.gz"
        || selected.command != "./echo-service"
        || selected.args != ["-tui"]
        || selected.asset_url.is_some()
        || selected.sha256.as_deref().is_some_and(|sha| sha != pin)
        || row["terminal"] != serde_json::json!({"enabled":true,"rows":30,"cols":100})
    {
        return Err("unexpected Echo TUI selection".into());
    }
    selected.sha256 = Some(pin.into());
    let installer = Installer::new(cache)?;
    let cold = installer.acquire(&selected, true, false)?;
    let warm = installer.acquire(&selected, true, true)?;
    if cold.reused
        || !warm.reused
        || warm.sha256 != pin
        || cold.sha256 != pin
        || warm.files != cold.files
        || warm.command != cold.command
        || !warm
            .command
            .canonicalize()?
            .starts_with(cache.canonicalize()?)
    {
        return Err("Echo TUI verification failed".into());
    }
    println!(
        "{}",
        serde_json::json!({"command":warm.command,"sha256":pin,"env":row["env"]})
    );
    Ok(())
}
