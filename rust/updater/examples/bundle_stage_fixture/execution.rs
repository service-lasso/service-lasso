//! Controlled generated canonical execution, never product activation authority.
use anyhow::{Result, ensure};
use lasso_updater::bundle::Materialization;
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
pub fn run(prepared: &mut Materialization, root: &Path) -> Result<()> {
    let workspace = root.join("generated-runtime-workspace");
    let catalog = root.join("generated-runtime-catalog");
    ensure!(
        !workspace.try_exists()? && !catalog.try_exists()?,
        "fresh controlled runtime required"
    );
    std::fs::create_dir(&catalog)?;
    let executable = prepared
        .directory()
        .join(format!("service-lasso{}", std::env::consts::EXE_SUFFIX));
    prepared.check()?;
    let mut command = Command::new(executable);
    command
        .args(["serve", "--workspace-root"])
        .arg(&workspace)
        .arg("--services-root")
        .arg(&catalog)
        .arg("--noautostart")
        .env_clear()
        .env("PATH", "")
        .env(
            "SERVICE_LASSO_API_TOKEN",
            "generated-owner-000000000000000000000000",
        )
        .env(
            "LASSO_OBSERVER_TOKEN",
            "generated-reader-00000000000000000000000",
        )
        .env(
            lasso_state::ARTIFACT_CUSTODY_ENV,
            prepared.profile().encoded()?,
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for name in ["SystemRoot", "SYSTEMROOT", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    let mut child = Owned(command.spawn()?);
    prepared.check()?;
    let stdout = child
        .0
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("controlled stdout absent"))?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut bytes = String::new();
        let result = BufReader::new(stdout).take(8192).read_line(&mut bytes);
        let _ = tx.send(result.map(|_| bytes));
    });
    let line = rx.recv_timeout(Duration::from_secs(20))??;
    let ready = lasso_state::decode_bounded_json(line.as_bytes())?;
    ensure!(
        ready["event"] == "ready",
        "controlled runtime readiness absent"
    );
    let record = lasso_state::read_native_instance(&workspace)?
        .ok_or_else(|| anyhow::anyhow!("controlled runtime binding absent"))?;
    ensure!(
        record.artifact_tag.as_deref() == Some(prepared.profile().tag()?.as_str()),
        "controlled runtime release association differs"
    );
    prepared.check()?;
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
    Ok(())
}
