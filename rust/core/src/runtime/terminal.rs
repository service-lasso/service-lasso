//! In-process custody only. Handles cannot be constructed from a PID or serialized.
use super::*;
use std::io;
#[cfg(target_os = "linux")]
use {
    lasso_process::terminal::{OwnedTerminal, Screen, SourceBinding, V2Screen},
    std::sync::{Arc, Weak},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    enabled: bool,
    rows: u16,
    cols: u16,
}
fn declaration(service: &V) -> Result<Option<Declaration>> {
    let Some(value) = service.get("terminal") else {
        return Ok(None);
    };
    let d: Declaration = serde_json::from_value(value.clone())?;
    ensure!(
        cfg!(target_os = "linux")
            && d.enabled
            && (1..=1000).contains(&d.rows)
            && (1..=1000).contains(&d.cols),
        "unsupported terminal settings"
    );
    ensure!(
        service["role"] != "provider"
            && service.get("healthchecks").is_none_or(|v| v
                .as_array()
                .is_some_and(|a| a.iter().all(|h| h["type"] == "process")))
            && ["ports", "endpoints", "stdin", "portmapping"]
                .iter()
                .all(|key| service.get(key).is_none()),
        "terminal requires process-only readiness"
    );
    Ok(Some(d))
}
pub(super) fn validate(service: &V) -> Result<()> {
    declaration(service).map(drop)
}

pub(super) enum Process {
    Ordinary(OwnedService),
    #[cfg(target_os = "linux")]
    Terminal(OwnedTerminal, Arc<SourceBinding>),
}
pub(super) struct Final {
    pub state: lasso_process::Snapshot,
    #[cfg(target_os = "linux")]
    pub closed: Option<Closed>,
}
#[cfg(target_os = "linux")]
pub(super) struct Closed {
    owner: Arc<SourceBinding>,
    screen: V2Screen,
}
#[cfg(target_os = "linux")]
impl Drop for Closed {
    fn drop(&mut self) {
        self.screen.bytes.fill(0);
    }
}
impl Process {
    pub(super) fn start(
        custodian: &Path,
        spec: LaunchSpec,
        service: &V,
        _service_root: &Path,
    ) -> Result<Self> {
        match declaration(service)? {
            #[cfg(target_os = "linux")]
            None if direct::enabled(service) => {
                Ok(Self::Ordinary(OwnedService::start_direct(custodian, spec)?))
            }
            None => Ok(Self::Ordinary(OwnedService::start(custodian, spec)?)),
            #[cfg(target_os = "linux")]
            Some(d) => {
                let mut spec = spec;
                spec.env
                    .entry("TERM".into())
                    .or_insert_with(|| "xterm-256color".into());
                let source = SourceBinding::capture(_service_root, service)?;
                let terminal = OwnedTerminal::start(custodian, spec, d.rows, d.cols)?;
                source.verify()?;
                Ok(Self::Terminal(terminal, Arc::new(source)))
            }
            #[cfg(not(target_os = "linux"))]
            Some(_) => bail!("terminal unsupported"),
        }
    }
    pub(super) fn status(&mut self) -> io::Result<lasso_process::Snapshot> {
        match self {
            Self::Ordinary(p) => p.status(),
            #[cfg(target_os = "linux")]
            Self::Terminal(p, _) => p.status(),
        }
    }
    pub(super) fn stop_snapshot(&mut self) -> io::Result<Final> {
        let state = match self {
            #[cfg(target_os = "linux")]
            Self::Terminal(p, owner) if p.v2_admitted() => {
                let (mut state, screen) = p.finish_v2_accounted()?;
                // Accounting never receives terminal bytes or private metadata.
                state.stdout.clear();
                state.stderr.clear();
                state.terminal = None;
                return Ok(Final {
                    state,
                    closed: Some(Closed {
                        owner: owner.clone(),
                        screen,
                    }),
                });
            }
            Self::Ordinary(p) => p.stop_snapshot()?,
            #[cfg(target_os = "linux")]
            Self::Terminal(p, _) => p.stop_snapshot()?,
        };
        Ok(Final {
            state,
            #[cfg(target_os = "linux")]
            closed: None,
        })
    }
}
#[cfg(target_os = "linux")]
pub struct Attachment {
    service: String,
    owner: Weak<SourceBinding>,
}
#[cfg(target_os = "linux")]
impl Attachment {
    /// Opaque same-launch comparison; never exposes or reconstructs an identity.
    pub fn same_launch(&self, other: &Self) -> bool {
        self.service == other.service && self.owner.ptr_eq(&other.owner)
    }
}
#[cfg(target_os = "linux")]
pub struct TerminalInputAttempted;
#[cfg(target_os = "linux")]
impl std::fmt::Display for TerminalInputAttempted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("terminal input outcome unavailable")
    }
}
#[cfg(target_os = "linux")]
impl std::fmt::Debug for TerminalInputAttempted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}
#[cfg(target_os = "linux")]
impl std::error::Error for TerminalInputAttempted {}
#[cfg(target_os = "linux")]
pub enum TerminalAuditRequest {
    Attach,
    Enable,
    Input(usize),
    Resize(u16, u16),
}
#[cfg(target_os = "linux")]
impl Runtime {
    pub fn attach_terminal(&self, id: &str) -> Result<Attachment> {
        ensure!(!self.blocked, "owner unavailable");
        let Process::Terminal(_, owner) = &self.live.get(id).context("no owner")?.process else {
            bail!("not a terminal")
        };
        Ok(Attachment {
            service: id.to_owned(),
            owner: Arc::downgrade(owner),
        })
    }
    fn terminal_owner(&mut self, handle: &Attachment) -> Result<&mut OwnedTerminal> {
        ensure!(!self.blocked, "owner unavailable");
        let Process::Terminal(terminal, owner) = &mut self
            .live
            .get_mut(&handle.service)
            .context("no owner")?
            .process
        else {
            bail!("not a terminal")
        };
        ensure!(
            handle.owner.ptr_eq(&Arc::downgrade(owner)),
            "stale terminal"
        );
        Ok(terminal)
    }
    pub fn read_terminal(&mut self, handle: &Attachment) -> Result<Screen> {
        Ok(self.terminal_owner(handle)?.read()?)
    }
    pub fn input_terminal(&mut self, handle: &Attachment, bytes: &[u8]) -> Result<()> {
        Ok(self.terminal_owner(handle)?.input(bytes)?)
    }
    /// Verify the held launch declaration, never a same-path replacement.
    pub fn verify_terminal_source(&self, handle: &Attachment) -> Result<()> {
        ensure!(!self.blocked, "owner unavailable");
        let Process::Terminal(_, owner) =
            &self.live.get(&handle.service).context("no owner")?.process
        else {
            bail!("not a terminal")
        };
        ensure!(
            handle.owner.ptr_eq(&Arc::downgrade(owner)),
            "stale terminal"
        );
        Ok(owner.verify()?)
    }
    pub fn verify_terminal_source_v2(&self, handle: &Attachment) -> Result<()> {
        if self.live.contains_key(&handle.service) {
            return self.verify_terminal_source(handle);
        }
        ensure!(!self.blocked, "owner unavailable");
        let closed = self
            .closed_terminals
            .get(&handle.service)
            .context("no terminal capture")?;
        ensure!(
            handle.owner.ptr_eq(&Arc::downgrade(&closed.owner)),
            "stale terminal"
        );
        Ok(closed.owner.verify()?)
    }
    /// Readiness for new control effects, without creating a grant or receipt.
    pub fn terminal_control_ready(&self, handle: &Attachment) -> Result<()> {
        self.verify_terminal_source(handle)?;
        self.validate_current()?;
        self.audit_ready()?;
        ensure!(
            !self.restart_doctor_busy()
                && !self.doctor_custody_occupied()?
                && self.setup_task.is_none()
                && !self.command_occupies_service(&handle.service),
            "terminal control custody occupied"
        );
        self.verify_terminal_source(handle)?;
        self.broker_effect_allowed()?;
        Ok(())
    }
    /// Closed authorization facts only. This is not an input-outcome receipt.
    pub fn record_terminal_request(
        &mut self,
        handle: &Attachment,
        request: &str,
        event: TerminalAuditRequest,
    ) -> Result<()> {
        self.record_terminal_request_checked(handle, request, event, &|| true)
    }
    pub fn record_terminal_request_checked(
        &mut self,
        handle: &Attachment,
        request: &str,
        event: TerminalAuditRequest,
        authorize: &dyn Fn() -> bool,
    ) -> Result<()> {
        self.verify_terminal_source(handle)?;
        self.audit_ready()?;
        ensure!(
            request.len() == 32
                && request
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "invalid terminal audit identity"
        );
        let (action, metadata) = match event {
            TerminalAuditRequest::Attach => ("service.terminal.v2.attach_requested", None),
            TerminalAuditRequest::Enable => ("service.terminal.v2.input_enable_requested", None),
            TerminalAuditRequest::Input(length) => {
                ensure!(
                    (1..=48_000).contains(&length),
                    "invalid terminal audit count"
                );
                (
                    "service.terminal.v2.input_requested",
                    Some(json!({"byteLength":length})),
                )
            }
            TerminalAuditRequest::Resize(rows, cols) => {
                lasso_process::terminal::dimensions(rows, cols)?;
                (
                    "service.terminal.v2.resize_requested",
                    Some(json!({"rows":rows,"cols":cols})),
                )
            }
        };
        self.verify_terminal_source(handle)?;
        self.broker_effect_allowed()?;
        ensure!(authorize(), "terminal authority expired");
        self.record_observation(&handle.service, action, request, true, metadata)
    }
    pub fn read_terminal_v2(&mut self, handle: &Attachment) -> Result<V2Screen> {
        if !self.live.contains_key(&handle.service) {
            ensure!(!self.blocked, "owner unavailable");
            let closed = self
                .closed_terminals
                .get_mut(&handle.service)
                .context("no terminal capture")?;
            ensure!(
                handle.owner.ptr_eq(&Arc::downgrade(&closed.owner)),
                "stale terminal"
            );
            if let Err(error) = closed.owner.verify() {
                self.closed_terminals.remove(&handle.service);
                return Err(error.into());
            }
            return Ok(V2Screen {
                bytes: std::mem::take(&mut closed.screen.bytes),
                dropped: std::mem::take(&mut closed.screen.dropped),
                running: false,
                rows: closed.screen.rows,
                cols: closed.screen.cols,
                age: closed.screen.age,
                idle: closed.screen.idle,
            });
        }
        self.verify_terminal_source(handle)?;
        Ok(self.terminal_owner(handle)?.read_v2()?)
    }
    pub fn resize_terminal_v2(&mut self, handle: &Attachment, rows: u16, cols: u16) -> Result<()> {
        self.resize_terminal_v2_checked(handle, rows, cols, &|| true)
    }
    pub fn resize_terminal_v2_checked(
        &mut self,
        handle: &Attachment,
        rows: u16,
        cols: u16,
        authorize: &dyn Fn() -> bool,
    ) -> Result<()> {
        self.terminal_control_ready(handle)?;
        ensure!(authorize(), "terminal authority expired");
        Ok(self.terminal_owner(handle)?.resize_v2(rows, cols)?)
    }
    /// Explicit operator-v2 bounded input only; legacy input retains its bound.
    pub fn input_terminal_v2(&mut self, handle: &Attachment, bytes: &[u8]) -> Result<()> {
        self.input_terminal_v2_checked(handle, bytes, &|| true)
    }
    pub fn input_terminal_v2_checked(
        &mut self,
        handle: &Attachment,
        bytes: &[u8],
        authorize: &dyn Fn() -> bool,
    ) -> Result<()> {
        ensure!(
            (1..=48_000).contains(&bytes.len()),
            "invalid terminal v2 input length"
        );
        self.terminal_control_ready(handle)?;
        ensure!(authorize(), "terminal authority expired");
        self.terminal_owner(handle)?
            .input_v2(bytes)
            .context(TerminalInputAttempted)
    }
    pub fn resize_terminal(&mut self, handle: &Attachment, rows: u16, cols: u16) -> Result<()> {
        Ok(self.terminal_owner(handle)?.resize(rows, cols)?)
    }
}
