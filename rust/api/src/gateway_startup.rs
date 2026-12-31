//! Local launcher controls. These never enter request/policy dispatch.
use anyhow::{Context, Result, bail, ensure};
use std::{path::PathBuf, sync::mpsc};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Policy {
    Automatic,
    Preferred,
    Fixed,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Startup {
    pub autostart: bool,
    pub auto_approve: bool,
    pub port: u16,
    pub policy: Policy,
}
impl Startup {
    pub fn parse(args: Vec<PathBuf>) -> Result<(Vec<PathBuf>, Self)> {
        let boundary = args
            .iter()
            .position(|s| s.to_str().is_some_and(|s| s.starts_with("--")))
            .unwrap_or(args.len());
        let paths = args[..boundary].to_vec();
        ensure!(
            (4..=5).contains(&paths.len()) && paths.iter().all(|p| p.is_absolute()),
            "expected absolute WORKSPACE SERVICES CUSTODIAN ENGINE [ENROLLMENT]"
        );
        let mut value = Self {
            autostart: true,
            auto_approve: false,
            port: 0,
            policy: Policy::Automatic,
        };
        let mut port = None;
        let mut policy = None;
        let mut noautostart = false;
        let mut auto_approve = false;
        let mut words = args[boundary..].iter();
        while let Some(word) = words.next() {
            match word.to_str() {
                Some("--noautostart") if !noautostart => {
                    noautostart = true;
                    value.autostart = false;
                }
                Some("--auto-approve") if !auto_approve => {
                    auto_approve = true;
                    value.auto_approve = true;
                }
                Some("--port") if port.is_none() => {
                    let text = words
                        .next()
                        .and_then(|s| s.to_str())
                        .ok_or_else(|| anyhow::anyhow!("missing port"))?;
                    ensure!(
                        !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()),
                        "invalid port"
                    );
                    let number = text.parse::<u16>()?;
                    ensure!(number > 0, "invalid port");
                    port = Some(number);
                }
                Some("--port-policy") if policy.is_none() => {
                    policy = Some(match words.next().and_then(|s| s.to_str()) {
                        Some("automatic") => Policy::Automatic,
                        Some("preferred") => Policy::Preferred,
                        Some("fixed") => Policy::Fixed,
                        _ => bail!("invalid port policy"),
                    });
                }
                _ => bail!("invalid startup option"),
            }
        }
        value.port = port.unwrap_or(0);
        value.policy = policy.unwrap_or(if port.is_some() {
            Policy::Preferred
        } else {
            Policy::Automatic
        });
        ensure!(
            value.policy != Policy::Fixed || port.is_some(),
            "fixed port required"
        );
        Ok((paths, value))
    }
    pub async fn bind(self) -> Result<tokio::net::TcpListener> {
        self.bind_with(|port| tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)))
            .await
    }

    async fn bind_with<T, F, Fut>(self, mut bind: F) -> Result<T>
    where
        F: FnMut(u16) -> Fut,
        Fut: std::future::Future<Output = std::io::Result<T>>,
    {
        match bind(self.port).await {
            Ok(listener) => return Ok(listener),
            Err(error)
                if self.policy == Policy::Fixed
                    || error.kind() != std::io::ErrorKind::AddrInUse =>
            {
                return Err(error)
                    .with_context(|| format!("initial gateway bind on port {}", self.port));
            }
            Err(_) => (),
        }
        // Match the allocator's unconfigured-range order, retaining the actual
        // bound socket instead of probing and reopening a selected pathname.
        let anchor = (self.policy == Policy::Preferred && self.port >= 4000).then_some(self.port);
        let ranges = if let Some(port) = anchor {
            [(u32::from(port) + 1, 65535), (4000, u32::from(port) - 1)]
        } else {
            [(4000, 65535), (1, 0)]
        };
        for (start, end) in ranges {
            for port in start..=end {
                match bind(port as u16).await {
                    Ok(listener) => return Ok(listener),
                    Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => (),
                    Err(error) => {
                        return Err(error)
                            .with_context(|| format!("fallback gateway bind on port {port}"));
                    }
                }
            }
        }
        bail!("port range exhausted")
    }
}
/// Interactive bytes carry no authority. Only EOF/read failure requests stop.
pub fn stdin_eof(stop: mpsc::Sender<()>) {
    std::thread::spawn(move || {
        use std::io::Read;
        let mut input = std::io::stdin().lock();
        let mut buffer = [0; 4096];
        loop {
            match input.read(&mut buffer) {
                Ok(0) => break,
                Ok(_) => (),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => (),
                Err(_) => break,
            }
        }
        let _ = stop.send(());
    });
}
/// Signals request the same owned teardown as stdin EOF. They never kill by PID.
pub fn signals(stop: mpsc::Sender<()>) -> Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;
        tokio::spawn(async move {
            tokio::select! { _ = interrupt.recv() => (), _ = terminate.recv() => () }
            let _ = stop.send(());
        });
    }
    #[cfg(windows)]
    {
        let mut interrupt = tokio::signal::windows::ctrl_c()?;
        let mut terminate = tokio::signal::windows::ctrl_break()?;
        tokio::spawn(async move {
            tokio::select! { _ = interrupt.recv() => (), _ = terminate.recv() => () }
            let _ = stop.send(());
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(extra: &[&str]) -> Vec<PathBuf> {
        let root = std::env::current_dir().unwrap();
        ["work", "services", "custodian", "engine"]
            .iter()
            .map(|s| root.join(s))
            .chain(extra.iter().map(PathBuf::from))
            .collect()
    }
    #[test]
    fn default_and_strict_options() {
        let (_, default) = Startup::parse(args(&[])).unwrap();
        assert_eq!(
            default,
            Startup {
                autostart: true,
                auto_approve: false,
                port: 0,
                policy: Policy::Automatic
            }
        );
        let (_, explicit) = Startup::parse(args(&[
            "--noautostart",
            "--auto-approve",
            "--port",
            "12345",
            "--port-policy",
            "fixed",
        ]))
        .unwrap();
        assert!(!explicit.autostart);
        assert!(explicit.auto_approve);
        assert_eq!(explicit.port, 12345);
        assert_eq!(explicit.policy, Policy::Fixed);
        for invalid in [
            vec!["--port", "0"],
            vec!["--port", "65536"],
            vec!["--port", "+12"],
            vec!["--port-policy", "fixed"],
            vec!["--port-policy", "other"],
            vec!["--noautostart", "--noautostart"],
            vec!["--auto-approve", "--auto-approve"],
            vec!["--port", "12", "--port", "13"],
            vec!["--unknown"],
        ] {
            assert!(Startup::parse(args(&invalid)).is_err(), "{invalid:?}");
        }
    }
    #[tokio::test]
    async fn fixed_refuses_occupied_preferred_holds_replacement() {
        let held = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = held.local_addr().unwrap().port();
        assert!(
            Startup {
                autostart: false,
                auto_approve: false,
                port,
                policy: Policy::Fixed
            }
            .bind()
            .await
            .is_err()
        );
        let next = Startup {
            autostart: false,
            auto_approve: false,
            port,
            policy: Policy::Preferred,
        }
        .bind()
        .await
        .unwrap();
        assert_ne!(next.local_addr().unwrap().port(), port);
        assert!(
            tokio::net::TcpListener::bind(next.local_addr().unwrap())
                .await
                .is_err()
        );
    }
    #[tokio::test]
    async fn deterministic_order_and_fail_closed_bind_errors() {
        use std::{cell::RefCell, io};
        let startup = Startup {
            autostart: false,
            auto_approve: false,
            port: 65534,
            policy: Policy::Preferred,
        };
        let attempted = RefCell::new(Vec::new());
        let selected = startup
            .bind_with(|port| {
                attempted.borrow_mut().push(port);
                std::future::ready(if port == 4000 {
                    Ok(port)
                } else {
                    Err(io::ErrorKind::AddrInUse.into())
                })
            })
            .await
            .unwrap();
        assert_eq!(selected, 4000);
        assert_eq!(*attempted.borrow(), [65534, 65535, 4000]);

        for (policy, fail_at, raw) in [
            (Policy::Fixed, 65534, 10013),
            (Policy::Preferred, 65534, 10013),
            (Policy::Preferred, 65535, 10013),
            (Policy::Preferred, 65535, 10022),
        ] {
            let attempted = RefCell::new(Vec::new());
            let error = Startup { policy, ..startup }
                .bind_with(|port| {
                    attempted.borrow_mut().push(port);
                    std::future::ready::<io::Result<u16>>(Err(if port == fail_at {
                        io::Error::from_raw_os_error(raw)
                    } else {
                        io::ErrorKind::AddrInUse.into()
                    }))
                })
                .await
                .unwrap_err();
            assert_eq!(
                error.downcast_ref::<io::Error>().unwrap().raw_os_error(),
                Some(raw)
            );
            let stage = if fail_at == 65534 {
                "initial"
            } else {
                "fallback"
            };
            assert!(
                error
                    .to_string()
                    .contains(&format!("{stage} gateway bind on port {fail_at}"))
            );
            assert_eq!(attempted.borrow().last(), Some(&fail_at));
        }
    }
}
