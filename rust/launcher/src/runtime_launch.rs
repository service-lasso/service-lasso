//! Canonical runtime staging. Existing gateway owns every API/service effect.
use crate::{components::Components, root};
use lasso_catalog::Result;
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    sync::atomic::{AtomicU8, Ordering},
    sync::mpsc,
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
    binding: Option<lasso_state::NativeInstance>,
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
enum Output {
    Line(Vec<u8>),
    End,
    Invalid,
}
fn observe(
    output: Output,
    running: &mut Running,
    workspace: &Path,
    services: &Path,
) -> Result<bool> {
    let Output::Line(line) = output else {
        return match output {
            Output::End => Ok(true),
            _ => Err("native output unavailable".into()),
        };
    };
    let value = lasso_state::decode_bounded_json(&line)?;
    if value["event"] == "native-binding" {
        if value.as_object().is_none_or(|v| v.len() != 3) || value["pid"] != running.child.id() {
            return Err("native binding producer mismatch".into());
        }
        let record: lasso_state::NativeInstance = serde_json::from_value(value["binding"].clone())?;
        record.validate()?;
        if lasso_state::read_native_instance(workspace)?.as_ref() != Some(&record)
            || record.services_id != lasso_state::native_catalog_id(services)?
            || running.binding.as_ref().is_some_and(|b| b != &record)
        {
            return Err("native binding namespace mismatch".into());
        }
        running.binding = Some(record);
    } else {
        if value["event"] == "ready" && running.binding.is_none() {
            return Err("native binding missing before ready".into());
        }
        std::io::stdout().write_all(&line)?;
        std::io::stdout().flush()?;
    }
    Ok(false)
}
fn prior_admission(
    workspace: &Path,
    services: &Path,
    record: &lasso_state::NativeInstance,
) -> Result<()> {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        match lasso_native::runtime::admit_prior_after_stop(workspace, services, record) {
            Ok(()) => return Ok(()),
            Err(error)
                if error
                    .downcast_ref::<lasso_state::Error>()
                    .is_some_and(|e| matches!(e, lasso_state::Error::Busy))
                    && Instant::now() < until =>
            {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(error) => return Err(error.into()),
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
    let mut nonce = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut nonce)
        .map_err(|_| "native command nonce unavailable")?;
    let nonce = nonce.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let _custody = lasso_state::CommandCustody::create(&workspace, &nonce)?;
    let mut command = Command::new(components.gateway());
    command
        .arg(&workspace)
        .arg(&services)
        .arg(components.custodian())
        .arg(components.policy())
        .args(options)
        .stdout(Stdio::piped())
        .env_clear()
        .env("LASSO_NATIVE_BINDING_PIPE", "1")
        .env("LASSO_NATIVE_COMMAND_NONCE", &nonce)
        .env(
            "LASSO_NATIVE_COMMAND_PARENT",
            std::process::id().to_string(),
        );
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
    let mut child = command.spawn()?;
    let output = child.stdout.take().ok_or("native output missing")?;
    let (send, receive) = mpsc::sync_channel(16);
    std::thread::spawn(move || {
        let mut reader = BufReader::new(output);
        loop {
            let mut line = Vec::new();
            match reader.by_ref().take(8193).read_until(b'\n', &mut line) {
                Ok(0) => {
                    let _ = send.send(Output::End);
                    return;
                }
                Ok(_) if line.len() <= 8192 && line.ends_with(b"\n") => {
                    if send.send(Output::Line(line)).is_err() {
                        return;
                    }
                }
                _ => {
                    let _ = send.send(Output::Invalid);
                    return;
                }
            }
        }
    });
    let mut running = Running {
        child,
        binding: None,
        components: Some(components),
    };
    let mut ended = false;
    let identity = running.components.as_mut().unwrap().check();
    let mut deadline = None;
    if identity.is_err() {
        signal(&running.child, 15)?;
        deadline = Some(Instant::now() + Duration::from_secs(15));
    }
    loop {
        while let Ok(output) = receive.try_recv() {
            ended |= observe(output, &mut running, &workspace, &services)?;
        }
        if let Some(status) = running.child.try_wait()? {
            let until = Instant::now() + Duration::from_secs(2);
            while !ended {
                let output = receive
                    .recv_timeout(until.saturating_duration_since(Instant::now()))
                    .map_err(|_| "native output completion unavailable")?;
                ended = observe(output, &mut running, &workspace, &services)?;
            }
            if let Some(record) = &running.binding {
                prior_admission(&workspace, &services, record)?;
            }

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
