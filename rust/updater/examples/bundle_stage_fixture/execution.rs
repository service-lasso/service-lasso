//! Controlled generated canonical execution, never product activation authority.
use anyhow::{Result, ensure};
use lasso_updater::bundle::Materialization;
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
struct Owned(Child);
impl Drop for Owned {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
fn readiness(mut reader: impl BufRead) -> Result<serde_json::Value> {
    let mut line = Vec::new();
    reader.by_ref().take(8193).read_until(b'\n', &mut line)?;
    ensure!(
        !line.is_empty() && line.len() <= 8192 && line.ends_with(b"\n"),
        "bounded newline readiness frame required"
    );
    let value = lasso_state::decode_bounded_json(&line)?;
    ensure!(
        value["event"] == "ready",
        "controlled runtime readiness absent"
    );
    Ok(value)
}
#[derive(Clone, Copy)]
enum Detach {
    No,
    Exit,
    Hold,
}
enum Prepared<'a> {
    Borrowed(&'a mut Materialization),
    Owned(Option<Box<Materialization>>),
}
impl std::ops::Deref for Prepared<'_> {
    type Target = Materialization;
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Borrowed(value) => value,
            Self::Owned(value) => value.as_ref().unwrap(),
        }
    }
}
impl std::ops::DerefMut for Prepared<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            Self::Borrowed(value) => value,
            Self::Owned(value) => value.as_mut().unwrap(),
        }
    }
}
pub fn run(
    prepared: &mut Materialization,
    root: &Path,
    mut on_capture: impl FnMut(
        &mut Materialization,
        &lasso_native::native_socket::Captured,
    ) -> Result<()>,
) -> Result<lasso_native::native_socket::Captured> {
    run_inner(
        &mut Prepared::Borrowed(prepared),
        root,
        Detach::No,
        |prepared, _, captured| on_capture(prepared, captured),
    )
}
pub fn run_owned(
    prepared: Materialization,
    root: &Path,
    mut on_capture: impl FnMut(
        Materialization,
        &mut lasso_native::native_socket::Verified,
        &lasso_native::native_socket::Captured,
    ) -> Result<Materialization>,
) -> Result<(Materialization, lasso_native::native_socket::Captured)> {
    let mut prepared = Prepared::Owned(Some(Box::new(prepared)));
    let captured = run_inner(
        &mut prepared,
        root,
        Detach::No,
        |slot, channel, captured| {
            let Prepared::Owned(value) = slot else {
                unreachable!()
            };
            let original = value.take().unwrap();
            *value = Some(Box::new(on_capture(*original, channel, captured)?));
            Ok(())
        },
    )?;
    let Prepared::Owned(Some(prepared)) = prepared else {
        unreachable!()
    };
    Ok((*prepared, captured))
}
pub fn run_detached(
    prepared: &mut Materialization,
    root: &Path,
    hold_for_kill: bool,
    mut on_capture: impl FnMut(
        &mut Materialization,
        &lasso_native::native_socket::Captured,
    ) -> Result<()>,
) -> Result<lasso_native::native_socket::Captured> {
    run_inner(
        &mut Prepared::Borrowed(prepared),
        root,
        if hold_for_kill {
            Detach::Hold
        } else {
            Detach::Exit
        },
        |prepared, _, captured| on_capture(prepared, captured),
    )
}
fn run_inner(
    prepared: &mut Prepared<'_>,
    root: &Path,
    detached: Detach,
    mut on_capture: impl FnMut(
        &mut Prepared<'_>,
        &mut lasso_native::native_socket::Verified,
        &lasso_native::native_socket::Captured,
    ) -> Result<()>,
) -> Result<lasso_native::native_socket::Captured> {
    let workspace = root.join("generated-runtime-workspace");
    let catalog = root.join("generated-runtime-catalog");
    let previous = root.join("generated-runtime-last-binding.json");
    if workspace.try_exists()? {
        let bytes = std::fs::read(&previous)?;
        ensure!(bytes.len() <= 8192, "bounded captured binding required");
        let expected: lasso_state::NativeInstance =
            serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
        ensure!(
            lasso_native::runtime::native_bound_stopped(&workspace, &catalog, &expected)?,
            "previous controlled runtime is not bound stopped"
        );
    } else {
        ensure!(
            !catalog.try_exists()? && !previous.try_exists()?,
            "fresh controlled runtime required"
        );
        let mut directories = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            directories.mode(0o700);
        }
        directories.create(&catalog)?;
    }
    let executable = prepared
        .directory()
        .join(format!("service-lasso{}", std::env::consts::EXE_SUFFIX));
    prepared.check()?;
    let mut random = [0u8; 64];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| anyhow::anyhow!("controlled credentials unavailable"))?;
    let token = |bytes: &[u8]| bytes.iter().map(|v| format!("{v:02x}")).collect::<String>();
    let admin = token(&random[..32]);
    let observer = token(&random[32..]);
    ensure!(admin != observer, "controlled credentials must differ");
    let mut command = Command::new(executable);
    command
        .args(["serve", "--workspace-root"])
        .arg(&workspace)
        .arg("--services-root")
        .arg(&catalog)
        .args(["--noautostart", "--port-policy", "automatic"])
        .env_clear()
        .env("PATH", "")
        .env("SERVICE_LASSO_API_TOKEN", &admin)
        .env("LASSO_OBSERVER_TOKEN", observer)
        .env(
            lasso_state::ARTIFACT_CUSTODY_ENV,
            prepared.profile().encoded()?,
        )
        .stdin(if !matches!(detached, Detach::No) {
            Stdio::inherit()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in ["SystemRoot", "SYSTEMROOT", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    let mut child = Owned(command.spawn()?);
    let mut stderr = child
        .0
        .stderr
        .take()
        .ok_or_else(|| anyhow::anyhow!("controlled stderr absent"))?;
    let (error_tx, error_rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stderr.by_ref().take(4097).read_to_end(&mut bytes);
        let _ = error_tx.send(result.map(|_| bytes));
    });
    prepared.check()?;
    let stdout = child
        .0
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("controlled stdout absent"))?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let _ = tx.send(readiness(BufReader::new(stdout)));
    });
    let ready = match rx.recv_timeout(Duration::from_secs(20))? {
        Ok(ready) => ready,
        Err(error) => {
            // Controlled qualification fixture only, bounded diagnostics; no
            // caller payload or credential is supplied through argument text.
            let stderr = error_rx
                .recv_timeout(Duration::from_secs(2))
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            anyhow::bail!(
                "controlled readiness failed: {error}; {}",
                String::from_utf8_lossy(&stderr)
            );
        }
    };
    ensure!(
        child.0.try_wait()?.is_none(),
        "controlled runtime exited before live readiness"
    );
    let record = lasso_state::read_native_instance(&workspace)?
        .ok_or_else(|| anyhow::anyhow!("controlled runtime binding absent"))?;
    ensure!(
        record.artifact_tag.as_deref() == Some(prepared.profile().tag()?.as_str()),
        "controlled runtime release association differs"
    );
    ensure!(
        ready["api"].as_str() == Some(record.api.as_str()),
        "controlled runtime endpoint differs"
    );
    prepared.check()?;
    let mut channel = lasso_native::native_socket::Verified::connect(
        &workspace,
        &catalog,
        record.clone(),
        admin.clone(),
        "admin",
    )
    .map_err(|_| anyhow::anyhow!("controlled owner possession refused"))?;
    let captured = channel
        .capture(&prepared.profile().tag()?)
        .map_err(|_| anyhow::anyhow!("controlled owner readback refused"))?;
    on_capture(prepared, &mut channel, &captured)?;
    if !matches!(detached, Detach::No) {
        // Generated Linux process-exit fixture only: the external controller
        // retains this inherited stdin pipe and owns the reparented child.
        use std::io::Write;
        println!(
            "{}",
            serde_json::json!({"classification":"generated-private-management-frame", "workspace":workspace,"catalog":catalog,"binding":record,"admin":admin,"canonicalPid":child.0.id()})
        );
        std::io::stdout().flush()?;
        if matches!(detached, Detach::Hold) {
            loop {
                std::thread::park();
            }
        }
        std::process::exit(0);
    }
    drop(channel);
    drop(child.0.stdin.take());
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(status) = child.0.try_wait()? {
            ensure!(status.success(), "controlled canonical shutdown failed");
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "controlled canonical shutdown deadline"
        );
        thread::sleep(Duration::from_millis(10));
    }
    ensure!(
        lasso_native::runtime::native_bound_stopped(&workspace, &catalog, &record)?,
        "controlled runtime stop unconfirmed"
    );
    prepared.check()?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    use std::io::Write;
    let mut output = options.open(previous)?;
    output.write_all(&serde_json::to_vec(&record)?)?;
    output.sync_all()?;
    Ok(captured)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ready_requires_bounded_complete_newline_frame() {
        assert!(readiness(&b"{\"event\":\"ready\"}"[..]).is_err());
        assert!(readiness(&b"{\"event\":\"ready\"}\n"[..]).is_ok());
        assert!(readiness(&vec![b'x'; 8194][..]).is_err());
        assert!(readiness(&b""[..]).is_err());
        assert!(readiness(&b"{\"event\":\"other\"}\n"[..]).is_err());
    }
}
