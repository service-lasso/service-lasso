//! Generated Linux command composition, no installed or live routing.
#[cfg(target_os = "linux")]
#[path = "manifest_normalization/composed.rs"]
mod composed;
#[cfg(target_os = "linux")]
#[path = "manifest_discovery/qualification.rs"]
mod qualification;
#[cfg(target_os = "linux")]
fn run() -> anyhow::Result<u8> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let command = lasso_native::template_cli::Command::parse(&args)?;
    let load = |root: &str| -> anyhow::Result<Vec<serde_json::Value>> {
        // The canonical reader opens the original root before report path resolution.
        // Refuse parent traversal; collapsing it could bypass a missing or aliased ancestor.
        let path = std::path::Path::new(root);
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()?.join(path)
        };
        anyhow::ensure!(
            !absolute
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir)),
            "parent traversal not qualified"
        );
        let mut lexical = std::path::PathBuf::new();
        for component in absolute.components() {
            match component {
                std::path::Component::CurDir => (),
                std::path::Component::ParentDir => unreachable!("parent traversal checked"),
                c => lexical.push(c.as_os_str()),
            }
        }
        Ok(qualification::capture_catalog(&lexical)?
            .rows
            .into_iter()
            .map(|row| row["manifest"].clone())
            .collect())
    };
    let current = load(command.core_root())?;
    let target = load(command.target_root())?;
    let rendered = command.render(current, target)?;
    print!("{}", rendered.stdout);
    Ok(rendered.exit_code)
}
#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    std::process::exit(i32::from(run()?));
}
#[cfg(not(target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("Linux qualification only")
}
