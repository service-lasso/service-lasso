mod client_env;
mod components;
#[cfg(target_os = "linux")]
mod fresh;
mod information;
mod native_socket;
mod runtime_commands;
mod runtime_launch;
#[cfg(target_os = "linux")]
mod sealed;
use lasso_catalog::{Installer, Result};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

fn root(key: &str, default: &str) -> Result<PathBuf> {
    let value = env::var_os(key).unwrap_or_else(|| default.into());
    checked_root(value)
}
fn checked_root(value: std::ffi::OsString) -> Result<PathBuf> {
    if value.is_empty() {
        return Err("empty root".into());
    }
    let path = std::path::absolute(value)?;
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("ambiguous root".into());
    }
    for p in path.ancestors() {
        match fs::symlink_metadata(p) {
            Ok(m) if !m.is_dir() || m.file_type().is_symlink() => {
                return Err("redirected path".into());
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => (),
        }
    }
    Ok(path)
}
fn configured(key: &str) -> bool {
    env::var_os(key).is_some_and(|s| !s.is_empty())
}
fn flags(args: &[String], names: &[&str]) -> bool {
    args.iter()
        .any(|arg| names.contains(&arg.split_once('=').map_or(arg.as_str(), |x| x.0)))
}
fn informational(args: &[String]) -> bool {
    flags(args, &["--help", "-help", "-h", "--version", "-V", "-v"])
        || matches!(
            args.iter()
                .find(|s| !s.starts_with('-'))
                .map(String::as_str),
            Some("help" | "version")
        )
}
fn explicit(client: &str, args: &[String]) -> bool {
    flags(args, &["--connections", "--profile"])
        || configured("SERVICE_LASSO_API_PROFILE")
        || configured("SERVICE_LASSO_CONNECTIONS_CONFIG")
        || match client {
            "cli" => {
                flags(args, &["--core-url", "--connection"])
                    || configured("SERVICE_LASSO_CORE_URL")
                    || configured("SERVICE_LASSO_CONNECTION")
            }
            "tui" => {
                flags(
                    args,
                    &[
                        "--api",
                        "-api",
                        "-connections",
                        "-profile",
                        "--connect",
                        "-connect",
                        "--demo",
                        "--setup",
                    ],
                ) || configured("SERVICE_LASSO_API_URL")
            }
            _ => false,
        }
}
fn manifest(services: &Path, id: &str) -> Result<Vec<u8>> {
    let dir = services.join(id);
    if !dir.symlink_metadata()?.is_dir() {
        return Err("invalid provider root".into());
    }
    let file = dir.join("service.json");
    let m = file.symlink_metadata()?;
    if !m.is_file() || m.len() > 1_048_576 {
        return Err("invalid provider metadata".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(file)?
        .take(1_048_577)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != m.len() {
        return Err("provider changed".into());
    }
    Ok(bytes)
}
fn run() -> Result<ExitCode> {
    let args = env::args_os()
        .skip(1)
        .map(|s| s.into_string().map_err(|_| "invalid argument"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if args
        .first()
        .is_some_and(|arg| arg == "init-fresh-operator-cache")
    {
        if args.len() != 1 {
            return Err("unexpected initialization arguments".into());
        }
        #[cfg(target_os = "linux")]
        {
            let workspace = root("SERVICE_LASSO_WORKSPACE_ROOT", "workspace")?;
            let services = root("SERVICE_LASSO_SERVICES_ROOT", "services")?;
            if fresh::FreshSelection::initialize(&workspace, &services).is_err() {
                eprintln!(
                    "Fresh cache initialization failed. Select an absent workspace under an existing private parent with SERVICE_LASSO_WORKSPACE_ROOT, and check for existing data."
                );
                return Err("fresh cache initialization failed".into());
            }
            println!("Fresh operator cache initialized.");
            return Ok(ExitCode::SUCCESS);
        }
        #[cfg(not(target_os = "linux"))]
        {
            eprintln!("Fresh operator cache initialization is unavailable on this platform.");
            return Err("fresh operator cache unavailable on this platform".into());
        }
    }
    if let Some(result) = information::run(&args) {
        return Ok(result);
    }
    if args.is_empty() {
        return runtime_launch::run(&[]);
    }
    if matches!(args[0].as_str(), "instance" | "start" | "stop" | "restart") {
        return runtime_commands::run(&args[0], &args[1..]);
    }
    if args[0] == "serve" {
        return runtime_launch::run(&args[1..]);
    }
    if args[0] == "--noautostart" {
        return runtime_launch::run(&args);
    }
    let mut words = args.into_iter();
    let client = words.next().ok_or("command required")?;
    let id = match client.as_str() {
        "cli" => "@cli",
        "tui" => "@tui",
        _ => return Err("unsupported command".into()),
    };
    let args = words.collect::<Vec<_>>();
    let offline = informational(&args);
    if !offline && !explicit(&client, &args) {
        return Err("explicit connection required".into());
    }
    if !offline {
        client_env::validate_origin(&client, &args)?;
    }
    let services = root("SERVICE_LASSO_SERVICES_ROOT", "services")?;
    let bytes = manifest(&services, id)?;
    let definition = lasso_state::decode_bounded_json(&bytes)?;
    let workspace = root("SERVICE_LASSO_WORKSPACE_ROOT", "workspace")?;
    #[cfg(target_os = "linux")]
    if let Some(fresh) = fresh::FreshSelection::discover(&workspace, &services)? {
        let verified = fresh.prepare(&definition, id, offline)?;
        if manifest(&services, id)? != bytes {
            return Err("provider changed".into());
        }
        if id == "@tui"
            && definition["version"] == "2026.12.25-378f5e4"
            && args.len() == 1
            && matches!(args[0].as_str(), "--version" | "-V" | "version")
        {
            println!("2026.12.25-378f5e4");
            return Ok(ExitCode::SUCCESS);
        }
        let sealed = sealed::Sealed::from_verified(&verified)?;
        fresh.verify()?;
        if manifest(&services, id)? != bytes {
            return Err("provider changed".into());
        }
        let status = sealed.launch(|child| configure_client(child, &args, &client))?;
        fresh.verify()?;
        return Ok(status_code(status));
    }
    let cache = workspace.join(".service-lasso-operators");
    if offline && !cache.is_dir() {
        return Err("client not prepared".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        if !cache.try_exists()? {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&cache)?;
        }
        let m = cache.symlink_metadata()?;
        if !m.is_dir() || m.mode() & 0o077 != 0 || m.uid() != unsafe { libc::geteuid() } {
            return Err("private client cache required".into());
        }
    }
    let installer = Installer::new(&cache)?;
    let program = installer.operator_command(&definition, id, offline)?;
    if manifest(&services, id)? != bytes {
        return Err("provider changed".into());
    }
    // The original Rust companion supports help but has no version subcommand.
    if id == "@tui"
        && definition["version"] == "2026.12.25-378f5e4"
        && args.len() == 1
        && matches!(args[0].as_str(), "--version" | "-V" | "version")
    {
        println!("2026.12.25-378f5e4");
        return Ok(ExitCode::SUCCESS);
    }
    let mut child = Command::new(program);
    configure_client(&mut child, &args, &client);
    Ok(status_code(child.status()?))
}
fn configure_client(child: &mut Command, args: &[String], client: &str) {
    child.args(args).env_clear();
    client_env::credentials(child, args, client);
    for (key, value) in env::vars_os() {
        let Some(name) = key.to_str() else {
            continue;
        };
        if matches!(
            name,
            "HOME"
                | "USER"
                | "USERNAME"
                | "USERPROFILE"
                | "APPDATA"
                | "LOCALAPPDATA"
                | "SystemRoot"
                | "SYSTEMROOT"
                | "TEMP"
                | "TMP"
                | "TMPDIR"
                | "PATH"
                | "TERM"
                | "COLORTERM"
                | "NO_COLOR"
                | "LANG"
                | "TZ"
                | "XDG_CONFIG_HOME"
                | "XDG_CACHE_HOME"
                | "XDG_STATE_HOME"
                | "SSL_CERT_FILE"
                | "SSL_CERT_DIR"
                | "SERVICE_LASSO_API_URL"
                | "SERVICE_LASSO_CORE_URL"
                | "SERVICE_LASSO_CONNECTION"
                | "SERVICE_LASSO_CONNECTIONS_CONFIG"
                | "SERVICE_LASSO_API_PROFILE"
        ) || name.starts_with("LC_")
        {
            child.env(key, value);
        }
    }
}
fn status_code(status: std::process::ExitStatus) -> ExitCode {
    ExitCode::from(
        status
            .code()
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or(1),
    )
}
fn main() -> ExitCode {
    run().unwrap_or_else(|_|{eprintln!("Service Lasso could not launch the verified client. Check the catalog, explicit connection and prepared release.");ExitCode::FAILURE})
}

// Generated test paths must begin beneath the physical host temporary directory.
// This never canonicalizes or admits a production caller's supplied workspace.
#[cfg(test)]
fn owned_test_root() -> tempfile::TempDir {
    let parent = std::env::temp_dir();
    #[cfg(target_os = "macos")]
    let parent = parent
        .canonicalize()
        .expect("existing physical temporary parent");
    tempfile::tempdir_in(parent).expect("owned test temporary root")
}
