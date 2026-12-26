//! Acquire only the checkout's exact, pinned operator providers for disposable tests.
use lasso_catalog::{Catalog, Host, Installer, resolve};
use std::path::Path;
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let cache = std::env::args_os()
        .nth(1)
        .ok_or("new cache directory required")?;
    let cache = Path::new(&cache);
    if !cache.is_absolute() || cache.try_exists()? {
        return Err("expected new absolute cache".into());
    }
    let catalog = Catalog::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services"))?;
    let installer = Installer::new(cache)?;
    let metadata = std::env::var_os("SERVICE_LASSO_QUALIFICATION_METADATA_TOKEN")
        .map(|v| v.into_string().map_err(|_| "invalid metadata credential"))
        .transpose()?;
    let mut evidence = serde_json::Map::new();
    for (id, repo) in [
        ("@cli", "service-lasso/service-lasso-cli"),
        ("@tui", "service-lasso/service-lasso-tui"),
    ] {
        let mut entries = catalog.entries.iter().filter(|row| row["id"] == id);
        let selection = resolve(entries.next().ok_or("provider missing")?, &Host::current())?;
        if entries.next().is_some()
            || selection.repo != repo
            || selection.sha256.is_none()
            || selection.tag != selection.version
            || !selection.args.is_empty()
        {
            return Err("unexpected operator declaration".into());
        }
        let cold = match &metadata {
            Some(token) => installer.qualify_operator(&selection, true, token)?,
            None => installer.acquire(&selection, true, false)?,
        };
        let warm = installer.acquire(&selection, true, true)?;
        if cold.reused
            || !warm.reused
            || Some(&cold.sha256) != selection.sha256.as_ref()
            || cold.files != warm.files
            || cold.command != warm.command
            || cold.sha256 != warm.sha256
            || !cold
                .command
                .canonicalize()?
                .starts_with(cache.canonicalize()?)
        {
            return Err("operator provenance failure".into());
        }
        let command = if id == "@tui" {
            let name = format!("service-lasso-tui-rs{}", std::env::consts::EXE_SUFFIX);
            if !warm.files.contains_key(&name) {
                return Err("missing catalog Rust companion".into());
            }
            warm.command.with_file_name(name)
        } else {
            warm.command
        };
        let file = command
            .file_name()
            .and_then(|f| f.to_str())
            .ok_or("invalid command")?;
        let binary_digest = warm.files.get(file).ok_or("missing inventory entry")?;
        evidence.insert(
            id.into(),
            serde_json::json!({
                "command":command,"version":selection.tag,"binarySha256":binary_digest,
                "sha256":cold.sha256,"offline":warm.reused
            }),
        );
    }
    println!("{}", serde_json::Value::Object(evidence));
    Ok(())
}
