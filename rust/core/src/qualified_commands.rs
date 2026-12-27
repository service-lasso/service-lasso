//! Read-only canonical commands admitted only by existing generated source capabilities.
//! This does not admit an ambient catalog, install a release, or grant runtime authority.
use std::io::Write;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "../examples/manifest_normalization/composed.rs"]
mod composed;
#[cfg(target_os = "linux")]
#[path = "../examples/manifest_discovery/qualification.rs"]
mod discovery;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "../examples/release_reader/qualification.rs"]
mod release;

pub fn recognizes(first: &str) -> bool {
    matches!(first, "release" | "template" | "readiness" | "diagnostics")
}

/// Write only static, non-source error text. No fallback or partial success report.
pub fn unavailable() -> u8 {
    rejected(2)
}
fn rejected(code: u8) -> u8 {
    let _ = std::io::stderr().write_all(b"native command unavailable\n");
    code
}
#[derive(Debug)]
struct OutputFailure;
impl std::fmt::Display for OutputFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("output unavailable")
    }
}
impl std::error::Error for OutputFailure {}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn emit(stdout: &mut impl Write, bytes: &[u8]) -> anyhow::Result<()> {
    stdout
        .write_all(bytes)
        .and_then(|()| stdout.flush())
        .map_err(|_| OutputFailure.into())
}

/// Execute under the caller's retained build/runtime custody guard, if required.
pub fn run(args: &[String]) -> u8 {
    match execute(args, &mut std::io::stdout().lock()) {
        Ok(code) => code,
        Err(error)
            if args.first().is_some_and(|s| s == "template")
                && error.downcast_ref::<OutputFailure>().is_none() =>
        {
            rejected(1)
        }
        Err(_) => unavailable(),
    }
}

fn execute(args: &[String], stdout: &mut impl Write) -> anyhow::Result<u8> {
    anyhow::ensure!(
        args.len() <= 64
            && args.iter().all(|a| a.len() <= 4096 && !a.contains('\0'))
            && args.iter().map(String::len).sum::<usize>() <= 65536,
        "argument limit"
    );
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = stdout;
    match args.first().map(String::as_str) {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Some("release") => {
            let held = release::capture(args)?;
            held.verify()?;
            emit(stdout, held.rendered.stdout.as_bytes())?;
            Ok(held.rendered.command_exit)
        }
        #[cfg(target_os = "linux")]
        Some("template") => {
            let command = crate::template_cli::Command::parse(args)?;
            let load = |root: &str| -> anyhow::Result<discovery::Catalog> {
                let path = std::path::Path::new(root);
                let absolute = if path.is_absolute() {
                    path.to_owned()
                } else {
                    std::env::current_dir()?.join(path)
                };
                anyhow::ensure!(
                    !absolute
                        .components()
                        .any(|c| matches!(c, std::path::Component::ParentDir)),
                    "parent traversal refused"
                );
                let normalized = absolute
                    .components()
                    .filter(|c| !matches!(c, std::path::Component::CurDir))
                    .collect::<std::path::PathBuf>();
                discovery::capture_catalog(&normalized)
            };
            let current = load(command.core_root())?;
            let target = load(command.target_root())?;
            let manifests = |held: &discovery::Catalog| {
                held.rows.iter().map(|r| r["manifest"].clone()).collect()
            };
            let rendered = command.render(manifests(&current), manifests(&target))?;
            current.verify()?;
            target.verify()?;
            emit(stdout, rendered.stdout.as_bytes())?;
            Ok(rendered.exit_code)
        }
        // No trusted live readiness/diagnostic observation capability is admitted here.
        _ => anyhow::bail!("source unavailable"),
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn catalog() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("DISCOVERY-QUALIFICATION"),
            b"generated-manifest-discovery-v1\n",
        )
        .unwrap();
        root
    }

    #[test]
    fn retained_catalog_refuses_marker_and_inventory_changes() {
        for inventory in [false, true] {
            let root = catalog();
            let held = discovery::capture_catalog(root.path()).unwrap();
            assert!(held.rows.is_empty());
            held.verify().unwrap();
            if inventory {
                std::fs::write(root.path().join("late-member"), b"late").unwrap();
            } else {
                std::fs::write(root.path().join("DISCOVERY-QUALIFICATION"), b"changed").unwrap();
            }
            assert!(held.verify().is_err());
        }
    }

    #[test]
    fn unavailable_and_unmarked_sources_write_no_success_report() {
        for args in [
            vec!["readiness"],
            vec!["diagnostics"],
            vec!["release", "verify-manifest", "/missing/service.json"],
            vec!["template", "check-upgrade", "/missing"],
        ] {
            let mut output = Vec::new();
            assert!(
                execute(
                    &args.into_iter().map(str::to_owned).collect::<Vec<_>>(),
                    &mut output
                )
                .is_err()
            );
            assert!(output.is_empty());
        }
    }

    #[test]
    fn template_flush_failure_is_not_success() {
        struct FailsFlush(Vec<u8>);
        impl Write for FailsFlush {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
            }
        }
        let current = catalog();
        let target = catalog();
        let args = vec![
            "template".into(),
            "check-upgrade".into(),
            target.path().to_str().unwrap().into(),
            "--core-services-root".into(),
            current.path().to_str().unwrap().into(),
            "--json".into(),
        ];
        let mut output = Vec::new();
        assert_eq!(execute(&args, &mut output).unwrap(), 0);
        assert!(serde_json::from_slice::<serde_json::Value>(&output).unwrap()["ok"] == true);
        assert!(execute(&args, &mut FailsFlush(Vec::new())).is_err());
    }
}
