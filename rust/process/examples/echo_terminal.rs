//! Generated-root acceptance only. No caller-selected service or workspace.
#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use lasso_process::{terminal::OwnedTerminal, LaunchSpec};
    use std::{
        collections::BTreeMap,
        env, fs,
        path::PathBuf,
        process::Command,
        thread,
        time::{Duration, Instant},
    };
    let bin = env::current_exe()?
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    use std::os::unix::fs::DirBuilderExt;
    let root = env::temp_dir().canonicalize()?.join(format!(
        "lasso-terminal-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::DirBuilder::new().mode(0o700).create(&root)?;
    eprintln!("Generated private terminal trial {}", root.display());
    let cache = root.join("cache");
    let selection = Command::new(bin.join("examples/acceptance_echo_terminal"))
        .arg(&cache)
        .output()?;
    assert!(selection.status.success(), "catalog acquisition failed");
    let row: serde_json::Value = serde_json::from_slice(&selection.stdout)?;
    let program = PathBuf::from(row["command"].as_str().unwrap()).canonicalize()?;
    assert!(program.starts_with(cache.canonicalize()?));
    let mut env: BTreeMap<String, String> = serde_json::from_value(row["env"].clone())?;
    for (key, file) in [
        ("ECHO_LOG_PATH", "echo.log"),
        ("ECHO_DB_PATH", "echo.sqlite"),
        ("ECHO_STATE_PATH", "state.json"),
    ] {
        assert_eq!(env[key], format!("${{SERVICE_ROOT}}/runtime/{file}"));
        env.insert(
            key.into(),
            root.join("runtime").join(file).to_str().unwrap().into(),
        );
    }
    fs::create_dir(root.join("runtime"))?;
    env.insert("TERM".into(), "xterm-256color".into());
    env.insert("HOME".into(), root.to_str().unwrap().into());
    let spec = LaunchSpec {
        program,
        lease_path: Some(root.join("custody.lock")),
        args: vec!["-tui".into()],
        cwd: root.clone(),
        env,
        ports: vec![],
        health: None,
        log_capacity: 65536,
        startup_timeout_ms: 5000,
    };
    let mut terminal = OwnedTerminal::start(&bin.join("lasso-process-custodian"), spec, 30, 100)?;
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut output = String::new();
    while Instant::now() < deadline {
        let snapshot = terminal.read()?;
        output.push_str(&String::from_utf8_lossy(&snapshot.bytes));
        assert!(snapshot.running && snapshot.dropped == 0 && output.len() <= 262144);
        if output.contains("\x1b[") && output.to_lowercase().contains("echo") {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(output.contains("\x1b[") && output.to_lowercase().contains("echo"));
    terminal.resize(35, 110)?;
    terminal.input(b"q")?;
    while terminal.read()?.running {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(20));
    }
    terminal.stop()?;
    assert_eq!(fs::metadata(root.join("custody.lock"))?.len(), 0);
    fs::remove_dir_all(root)?;
    println!(
        "{}",
        serde_json::json!({"ok":true,"catalogSha256":row["sha256"],"input":true,"teardown":true})
    );
    Ok(())
}
#[cfg(not(target_os = "linux"))]
fn main() {
    panic!("Linux terminal trial required");
}
