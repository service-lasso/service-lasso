//! Direct owner transport lifecycle. No canonical wrapper or user workspace.
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};
struct Fixture {
    root: Option<tempfile::TempDir>,
    owner: Option<Child>,
    success: bool,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        Self {
            root: Some(root),
            owner: None,
            success: false,
        }
    }
    fn workspace(&self) -> PathBuf {
        self.root.as_ref().unwrap().path().join("workspace")
    }
    fn command(&self) -> Command {
        let catalog = self.root.as_ref().unwrap().path().join("catalog");
        let workspace = self.workspace();
        if !workspace.exists() {
            drop(lasso_state::create_private_workspace(&workspace).unwrap());
        }
        for path in [catalog.clone()] {
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(path).unwrap();
        }
        let mut bytes = [0u8; 64];
        SystemRandom::new().fill(&mut bytes).unwrap();
        let token = |b: &[u8]| b.iter().map(|v| format!("{v:02x}")).collect::<String>();
        let mut command = Command::new(env!("CARGO_BIN_EXE_lasso-gateway"));
        command
            .args([
                self.workspace(),
                catalog,
                PathBuf::from(env!("CARGO_BIN_EXE_lasso-gateway")).with_file_name(format!(
                    "lasso-process-custodian{}",
                    std::env::consts::EXE_SUFFIX
                )),
                PathBuf::from(env!("CARGO_BIN_EXE_lasso-api")),
            ])
            .env_clear()
            .env("PATH", "")
            .env("SERVICE_LASSO_API_TOKEN", token(&bytes[..32]))
            .env("LASSO_OBSERVER_TOKEN", token(&bytes[32..]));
        for key in ["SystemRoot", "SYSTEMROOT", "TEMP", "TMP"] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command
    }
    fn start(&mut self) -> Value {
        let mut child = self
            .command()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let output = child.stdout.take().unwrap();
        self.owner = Some(child);
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut line = String::new();
            let result = BufReader::new(output).take(8193).read_line(&mut line);
            let _ = tx.send(result.map(|_| line));
        });
        let line = rx.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
        let ready: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(ready["event"], "ready");
        ready
    }
    fn clean_stop(&mut self) {
        let child = self.owner.as_mut().unwrap();
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        self.owner = None;
        assert!(
            !self
                .workspace()
                .join(".service-lasso/native-instance.json")
                .exists()
        );
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(child) = self.owner.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if !self.success
            && let Some(root) = self.root.take()
        {
            eprintln!("Retained controlled direct owner fixture {:?}", root.keep());
        }
    }
}
#[test]
fn direct_http_clean_stop_reopens_the_same_workspace() {
    let mut fixture = Fixture::new();
    let first = fixture.start();
    fixture.clean_stop();
    let second = fixture.start();
    assert_ne!(first["api"], Value::Null);
    assert_ne!(second["api"], Value::Null);
    fixture.clean_stop();
    fixture.success = true;
}
#[cfg(target_os = "linux")]
#[test]
fn direct_http_owner_loss_retains_locator_and_refuses_reopen() {
    use std::os::fd::{AsRawFd, FromRawFd};
    let mut fixture = Fixture::new();
    let ready = fixture.start();
    let pid = ready["pid"].as_u64().unwrap() as u32;
    // Acquire the process reference before validating its ownership/executable.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as i32;
    assert!(fd >= 0);
    let process = unsafe { std::fs::File::from_raw_fd(fd) };
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    let parent = fixture.owner.as_ref().unwrap().id();
    assert!(
        status
            .lines()
            .any(|line| line == format!("PPid:\t{parent}"))
    );
    assert_eq!(
        std::fs::read_link(format!("/proc/{pid}/exe")).unwrap(),
        std::fs::canonicalize(env!("CARGO_BIN_EXE_lasso-api")).unwrap()
    );
    let locator = fixture
        .workspace()
        .join(".service-lasso/native-instance.json");
    let before = std::fs::read(&locator).unwrap();
    fixture.owner.as_mut().unwrap().kill().unwrap();
    fixture.owner.as_mut().unwrap().wait().unwrap();
    fixture.owner = None;
    let mut event = libc::pollfd {
        fd: process.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    assert_eq!(unsafe { libc::poll(&mut event, 1, 10000) }, 1);
    assert_ne!(event.revents & libc::POLLIN, 0);
    assert_eq!(std::fs::read(&locator).unwrap(), before);
    let refused = fixture.command().output().unwrap();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("legacy state requires migration"));
    assert_eq!(std::fs::read(locator).unwrap(), before);
    fixture.success = true;
}
