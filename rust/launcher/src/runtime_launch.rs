//! Canonical runtime staging. Existing gateway owns every API/service effect.
use crate::{components::Components, root};
use lasso_catalog::Result;
use std::{
    path::PathBuf,
    process::{Command, ExitCode},
    sync::atomic::{AtomicU8, Ordering},
    time::{Duration, Instant},
};
static STOP: AtomicU8 = AtomicU8::new(0);
struct Signals {
    #[cfg(unix)]
    ids: Vec<signal_hook_registry::SigId>,
}
impl Signals {
    fn install() -> Result<Self> {
        STOP.store(0, Ordering::SeqCst);
        #[cfg(unix)]
        {
            let mut ids = Vec::new();
            for number in [libc::SIGINT, libc::SIGTERM] {
                ids.push(unsafe {
                    signal_hook_registry::register(number, move || {
                        STOP.store(number as u8, Ordering::SeqCst);
                    })
                }?);
            }
            Ok(Self { ids })
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
            if unsafe { SetConsoleCtrlHandler(Some(console), 1) } == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            Ok(Self {})
        }
        #[cfg(not(any(unix, windows)))]
        {
            Err("native signal platform unavailable".into())
        }
    }
}
#[cfg(windows)]
unsafe extern "system" fn console(kind: u32) -> i32 {
    if kind <= 1 {
        STOP.store(1, Ordering::SeqCst);
        1
    } else {
        0
    }
}
impl Drop for Signals {
    fn drop(&mut self) {
        #[cfg(unix)]
        for id in self.ids.drain(..) {
            signal_hook_registry::unregister(id);
        }
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(console), 0);
        }
    }
}
fn signal(child: &std::process::Child, number: u8) -> Result<()> {
    #[cfg(unix)]
    if unsafe { libc::kill(child.id() as i32, i32::from(number)) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    #[cfg(windows)]
    {
        let _ = number;
        if unsafe { windows_sys::Win32::System::Console::GenerateConsoleCtrlEvent(1, child.id()) }
            == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}
struct Running {
    child: std::process::Child,
    components: Option<Components>,
}
impl Drop for Running {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            if self.child.wait().is_err()
                && let Some(components) = self.components.take()
            {
                components.retain();
            }
        }
    }
}
pub fn run(args: &[String]) -> Result<ExitCode> {
    let mut services = None;
    let mut workspace = None;
    let mut options = Vec::new();
    let mut words = args.iter();
    let mut skip = false;
    let mut port = false;
    let mut policy = false;
    while let Some(word) = words.next() {
        match word.as_str() {
            "--services-root" if services.is_none() => {
                services = Some(words.next().ok_or("missing services root")?.clone())
            }
            "--workspace-root" if workspace.is_none() => {
                workspace = Some(words.next().ok_or("missing workspace root")?.clone())
            }
            "--noautostart" if !skip => {
                skip = true;
                options.push(word.clone());
            }
            "--port" if !port => {
                port = true;
                let value = words.next().ok_or("missing port")?;
                if value.is_empty()
                    || !value.bytes().all(|b| b.is_ascii_digit())
                    || value.parse::<u16>().ok().is_none_or(|n| n == 0)
                {
                    return Err("invalid port".into());
                }
                options.extend([word.clone(), value.clone()]);
            }
            "--port-policy" if !policy => {
                policy = true;
                let value = words.next().ok_or("missing port policy")?;
                if !matches!(value.as_str(), "automatic" | "preferred" | "fixed") {
                    return Err("invalid port policy".into());
                }
                options.extend([word.clone(), value.clone()]);
            }
            _ => return Err("unsupported runtime option".into()),
        }
    }
    if options.windows(2).any(|p| p == ["--port-policy", "fixed"]) && !port {
        return Err("fixed port required".into());
    }
    fn selected(value: Option<String>, key: &str, default: &str) -> Result<PathBuf> {
        if let Some(value) = value {
            crate::checked_root(value.into())
        } else {
            root(key, default)
        }
    }
    let services = selected(services, "SERVICE_LASSO_SERVICES_ROOT", "services")?;
    let workspace = selected(workspace, "SERVICE_LASSO_WORKSPACE_ROOT", "workspace")?;
    let admin =
        std::env::var("SERVICE_LASSO_API_TOKEN").map_err(|_| "native owner credential required")?;
    let observer =
        std::env::var("LASSO_OBSERVER_TOKEN").map_err(|_| "native observer credential required")?;
    if admin == observer
        || [&admin, &observer]
            .iter()
            .any(|s| !(32..=512).contains(&s.len()) || !s.bytes().all(|b| b.is_ascii_graphic()))
    {
        return Err("distinct native credentials required".into());
    }
    let mut components = Components::load()?;
    // Refuse non-native existing workspaces through the unchanged owner API.
    let _fresh = if !workspace.exists() {
        Some(lasso_state::create_private_workspace(&workspace)?)
    } else {
        None
    };
    drop(_fresh);
    let mut command = Command::new(components.gateway());
    command
        .arg(&workspace)
        .arg(&services)
        .arg(components.custodian())
        .arg(components.policy())
        .args(options)
        .env_clear();
    for name in [
        "SERVICE_LASSO_API_TOKEN",
        "LASSO_OBSERVER_TOKEN",
        "LASSO_MCP_READ_TOKEN",
        "LASSO_MCP_AUDIT_TOKEN",
        "LASSO_MCP_LOG_TOKEN",
        "LASSO_MCP_LIFECYCLE_TOKEN",
        "LASSO_MCP_UPDATE_TOKEN",
        "LASSO_MCP_RUNTIME_TOKEN",
        "LASSO_MCP_CONFIG_TOKEN",
        "LASSO_BROKER_STATUS_TARGET",
        "LASSO_BROKER_STATUS_TOKEN",
        "LASSO_VIEWER_INGRESS_PUBLIC_KEY",
        "LASSO_VIEWER_INGRESS_WORKSPACE",
        "LASSO_WRITABLE_CATALOG",
        "LASSO_BROWSER_SESSION_TTL_SECONDS",
        "SystemRoot",
        "SYSTEMROOT",
        "TEMP",
        "TMP",
    ] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x00000200);
    }
    let _signals = Signals::install()?;
    components.check()?;
    let child = command.spawn()?;
    let mut running = Running {
        child,
        components: Some(components),
    };
    let identity = running.components.as_mut().unwrap().check();
    let mut deadline = None;
    if identity.is_err() {
        signal(&running.child, 15)?;
        deadline = Some(Instant::now() + Duration::from_secs(15));
    }
    loop {
        if let Some(status) = running.child.try_wait()? {
            running.components.as_mut().unwrap().check()?;
            identity?;
            return Ok(ExitCode::from(
                status
                    .code()
                    .and_then(|v| u8::try_from(v).ok())
                    .unwrap_or(1),
            ));
        }
        let requested = STOP.swap(0, Ordering::SeqCst);
        if requested != 0 && deadline.is_none() {
            signal(&running.child, requested)?;
            deadline = Some(Instant::now() + Duration::from_secs(15));
        }
        if deadline.is_some_and(|until| Instant::now() >= until) {
            let _ = running.child.kill();
            running.child.wait()?;
            return Err("native teardown deadline exceeded".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
