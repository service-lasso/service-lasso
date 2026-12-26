//! Exact Linux catalog releases for generated store rehearsals only.
use lasso_catalog::{Catalog, Host, Installer, resolve};
use std::path::PathBuf;
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(args.next().ok_or("missing generated root")?);
    let name = args.next().ok_or("missing service")?;
    if !cfg!(all(target_os = "linux", target_arch = "x86_64"))
        || args.next().is_some()
        || root.canonicalize()? != root
        || !root
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.starts_with("lasso-migration-"))
        || root.join("cache").try_exists()?
        || !std::fs::symlink_metadata(root.join("REHEARSAL"))?.is_file()
        || std::fs::read(root.join("REHEARSAL"))? != b"generated-only-v1\n"
    {
        return Err("fresh Linux rehearsal required".into());
    }
    let id = name.to_str().ok_or("invalid service")?;
    let (repo, tag, asset, pin) = match id {
        "openobserve" => (
            "service-lasso/lasso-openobserve",
            "2026.8.13-f908994",
            "lasso-openobserve-v0.10.8-rc4-linux.tar.gz",
            "1406765be5a178cdc5aae620921f4ec1bda5ee717c390e1cfb8191331234ae86",
        ),
        "@localcert" => (
            "service-lasso/lasso-localcert",
            "2026.5.2-24e7d2f",
            "lasso-localcert-0.1.0-linux.tar.gz",
            "08c9cd0ac2565721c5e4cc1fa4e6397adcc2205a1807c3c4ba0f7e14c9605e46",
        ),
        _ => return Err("unknown store".into()),
    };
    let catalog = Catalog::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../services"))?;
    let mut rows = catalog.entries.iter().filter(|v| v["id"] == id);
    let mut selection = resolve(rows.next().ok_or("missing service")?, &Host::current())?;
    if rows.next().is_some()
        || selection.repo != repo
        || selection.tag != tag
        || selection.asset_name != asset
        || selection.asset_url.is_some()
        || selection.sha256.as_deref().is_some_and(|s| s != pin)
        || !selection.args.is_empty()
    {
        return Err("catalog declaration changed".into());
    }
    let expected_command = if id == "openobserve" {
        "openobserve"
    } else {
        "localcert"
    };
    if selection.command.trim_start_matches("./") != expected_command {
        return Err("unexpected catalog command".into());
    }
    selection.sha256 = Some(pin.into());
    let installer = Installer::new(&root.join("cache"))?;
    let cold = installer.acquire(&selection, true, false)?;
    let warm = installer.acquire(&selection, true, true)?;
    if cold.sha256 != pin
        || warm.sha256 != pin
        || cold.reused
        || !warm.reused
        || warm.files != cold.files
        || !warm.command.canonicalize()?.starts_with(root.join("cache"))
    {
        return Err("invalid acquisition receipt".into());
    }
    let tool = if id == "@localcert" {
        if !warm.files.contains_key("mkcert") {
            return Err("missing catalog setup tool".into());
        }
        warm.command.with_file_name("mkcert")
    } else {
        warm.command
    };
    println!("{}", tool.display());
    Ok(())
}
