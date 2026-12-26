//! In-process custody only. Handles cannot be constructed from a PID or serialized.
use super::*;
use std::io;
#[cfg(target_os = "linux")]
use {
    lasso_process::terminal::{OwnedTerminal, Screen, SourceBinding},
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
    pub(super) fn stop_snapshot(&mut self) -> io::Result<lasso_process::Snapshot> {
        match self {
            Self::Ordinary(p) => p.stop_snapshot(),
            #[cfg(target_os = "linux")]
            Self::Terminal(p, _) => p.stop_snapshot(),
        }
    }
}
#[cfg(target_os = "linux")]
pub struct Attachment {
    service: String,
    owner: Weak<SourceBinding>,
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
    pub fn read_terminal_v2(&mut self, handle: &Attachment) -> Result<Screen> {
        self.verify_terminal_source(handle)?;
        self.read_terminal(handle)
    }
    pub fn resize_terminal_v2(&mut self, handle: &Attachment, rows: u16, cols: u16) -> Result<()> {
        self.verify_terminal_source(handle)?;
        self.resize_terminal(handle, rows, cols)
    }
    /// Explicit operator-v2 bounded input only; legacy input retains its bound.
    pub fn input_terminal_v2(&mut self, handle: &Attachment, bytes: &[u8]) -> Result<()> {
        self.verify_terminal_source(handle)?;
        Ok(self.terminal_owner(handle)?.input_v2(bytes)?)
    }
    pub fn resize_terminal(&mut self, handle: &Attachment, rows: u16, cols: u16) -> Result<()> {
        Ok(self.terminal_owner(handle)?.resize(rows, cols)?)
    }
}
