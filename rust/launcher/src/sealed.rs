//! Linux execution snapshots for independently verified fresh archives.
use lasso_catalog::{Result, VerifiedOperatorArchive};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
    os::fd::{AsRawFd, FromRawFd},
    path::PathBuf,
    process::{Command, ExitStatus},
};
const LIMIT: usize = 512 * 1024 * 1024;
pub(crate) struct Sealed {
    file: File,
}
impl Sealed {
    pub(crate) fn from_verified(archive: &VerifiedOperatorArchive) -> Result<Self> {
        let expected = archive
            .inventory()
            .get(archive.command_name())
            .ok_or("verified command missing")?;
        Self::new(archive.command(), expected)
    }
    fn new(bytes: &[u8], expected: &str) -> Result<Self> {
        if bytes.is_empty()
            || bytes.len() > LIMIT
            || expected.len() != 64
            || format!("{:x}", Sha256::digest(bytes)) != expected
        {
            return Err("verified executable digest changed".into());
        }
        let fd = unsafe {
            libc::memfd_create(
                c"service-lasso-client".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let mut file = unsafe { File::from_raw_fd(fd) };
        if unsafe { libc::fchmod(file.as_raw_fd(), 0o700) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        file.write_all(bytes)?;
        let seals =
            libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_ADD_SEALS, seals) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let actual = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GET_SEALS) };
        if actual < 0 || actual & seals != seals {
            return Err("executable sealing unavailable".into());
        }
        file.seek(SeekFrom::Start(0))?;
        Ok(Self { file })
    }
    fn path(&self) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", self.file.as_raw_fd()))
    }
    pub(crate) fn launch(&self, configure: impl FnOnce(&mut Command)) -> Result<ExitStatus> {
        let mut child = Command::new(self.path());
        configure(&mut child);
        Ok(child.status()?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sealed_bytes_are_immutable_and_executable() {
        let bytes = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let digest = format!("{:x}", Sha256::digest(&bytes));
        let pinned = Sealed::new(&bytes, &digest).unwrap();
        assert!(
            std::fs::OpenOptions::new()
                .write(true)
                .open(pinned.path())
                .and_then(|mut f| f.write_all(b"x"))
                .is_err()
        );
        assert!(
            pinned
                .launch(|c| {
                    c.arg("--list").stdout(std::process::Stdio::null());
                })
                .unwrap()
                .success()
        );
        assert!(Sealed::new(b"changed", &digest).is_err());
    }
    #[test]
    #[ignore = "requires generated private pinned operator archive"]
    fn verified_archive_runs_sealed_version() {
        let home = PathBuf::from(std::env::var_os("LASSO_COLD_HOME").unwrap());
        let role = std::env::var("LASSO_COLD_OPERATOR").unwrap();
        let dir = home.join("services").join(&role);
        let manifest =
            serde_json::from_slice(&std::fs::read(dir.join("service.json")).unwrap()).unwrap();
        let bytes = std::fs::read(dir.join("candidate.archive")).unwrap();
        let archive =
            lasso_catalog::verify_fresh_operator_archive(&manifest, &role, &bytes).unwrap();
        let sealed = Sealed::from_verified(&archive).unwrap();
        assert!(
            sealed
                .launch(|c| {
                    c.arg("--version")
                        .env_clear()
                        .env("PATH", "")
                        .stdout(std::process::Stdio::null());
                })
                .unwrap()
                .success()
        );
    }
    #[test]
    #[ignore = "requires generated Core and attached terminal for TUI"]
    fn verified_archive_runs_connected_client() {
        let home = PathBuf::from(std::env::var_os("LASSO_COLD_HOME").unwrap());
        let role = std::env::var("LASSO_COLD_OPERATOR").unwrap();
        let run_home = std::env::var_os("LASSO_EXEC_HOME").unwrap();
        let origin = std::env::var("LASSO_EXEC_ORIGIN").unwrap();
        let token = std::env::var("LASSO_EXEC_TOKEN").unwrap();
        let dir = home.join("services").join(&role);
        let manifest =
            serde_json::from_slice(&std::fs::read(dir.join("service.json")).unwrap()).unwrap();
        let bytes = std::fs::read(dir.join("candidate.archive")).unwrap();
        let archive =
            lasso_catalog::verify_fresh_operator_archive(&manifest, &role, &bytes).unwrap();
        let sealed = Sealed::from_verified(&archive).unwrap();
        let status = sealed
            .launch(|child| {
                child
                    .env_clear()
                    .env("PATH", "")
                    .env("HOME", &run_home)
                    .env("TERM", "xterm-256color");
                if role == "@cli" {
                    child
                        .args(["--core-url", &origin, "operator", "services", "--json"])
                        .env("SERVICE_LASSO_CORE_TOKEN", &token)
                        .stdout(std::process::Stdio::null());
                } else {
                    child
                        .args(["--api", &origin, "--no-mouse"])
                        .env("SERVICE_LASSO_API_TOKEN", &token);
                }
            })
            .unwrap();
        assert!(status.success());
    }
}
