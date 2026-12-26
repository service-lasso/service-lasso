#![cfg(target_os = "linux")]
use lasso_native::runtime::{Runtime, terminal::Attachment};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};
fn open(dir: &Path, service: &Value) -> anyhow::Result<Runtime> {
    let root = dir.join("workspace");
    let catalog = dir.join("services");
    let folder = catalog.join("echo-tui");
    fs::create_dir_all(&folder)?;
    fs::create_dir_all(&root)?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
    fs::write(folder.join("service.json"), serde_json::to_vec(service)?)?;
    Runtime::open(&root, &catalog, &tool("custodian"))
}
fn tool(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_BIN_EXE_lasso-native")).with_file_name(format!("lasso-process-{name}"))
}
fn request(rt: &mut Runtime, action: &str) -> anyhow::Result<Value> {
    rt.dispatch(serde_json::from_value(
        json!({"action":action,"generation":rt.revision(),"serviceId":"echo-tui"}),
    )?)
}
fn screen(rt: &mut Runtime, h: &Attachment, text: &str) -> anyhow::Result<()> {
    let until = Instant::now() + Duration::from_secs(8);
    let mut seen = String::new();
    while Instant::now() < until {
        let r = rt.read_terminal(h)?;
        assert!(r.running && r.dropped == 0);
        seen.push_str(&String::from_utf8_lossy(&r.bytes));
        if seen.to_lowercase().contains(text) {
            return Ok(());
        }
        assert!(seen.len() < 262144);
        thread::sleep(Duration::from_millis(25));
    }
    anyhow::bail!("terminal screen deadline")
}
fn fixture() -> Value {
    json!({"id":"echo-tui","name":"Echo","executable":tool("fixture"),"args":["pty"],"terminal":{"enabled":true,"rows":30,"cols":100}})
}
#[test]
fn handle_is_bound_to_one_launch() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut rt = open(dir.path(), &fixture())?;
    assert!(rt.attach_terminal("echo-tui").is_err());
    request(&mut rt, "start")?;
    let handle = rt.attach_terminal("echo-tui")?;
    screen(&mut rt, &handle, "size=30x100")?;
    rt.resize_terminal(&handle, 44, 90)?;
    rt.input_terminal(&handle, b"private-terminal-message\n")?;
    screen(&mut rt, &handle, "size=44x90")?;
    let logs = rt.private_output("echo-tui")?;
    assert!(logs.stdout.is_empty() && logs.stderr.is_empty());
    request(&mut rt, "restart")?;
    assert!(rt.read_terminal(&handle).is_err());
    assert!(rt.input_terminal(&handle, b"no\n").is_err());
    assert!(rt.resize_terminal(&handle, 20, 20).is_err());
    let fresh = rt.attach_terminal("echo-tui")?;
    screen(&mut rt, &fresh, "size=30x100")?;
    rt.shutdown()?;
    drop(rt);
    let mut rt = open(dir.path(), &fixture())?;
    request(&mut rt, "start")?;
    assert!(rt.read_terminal(&fresh).is_err());
    rt.shutdown()?;
    let bytes = fs::read_to_string(
        dir.path()
            .join("workspace/.service-lasso/native-state/state.json"),
    )?;
    assert!(!bytes.contains("private-terminal-message"));
    Ok(())
}
#[test]
fn rejects_incompatible_terminal_before_launch() -> anyhow::Result<()> {
    for patch in [
        json!({"terminal":null}),
        json!({"terminal":{"rows":0,"cols":80,"enabled":true}}),
        json!({"terminal":{"rows":20,"cols":80,"enabled":true,"extra":1}}),
        json!({"healthchecks":[{"type":"tcp","port":9080}]}),
        json!({"ports":{"service":9888}}),
    ] {
        let dir = tempfile::tempdir()?;
        let mut m = fixture();
        m.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        let mut rt = open(dir.path(), &m)?;
        {
            assert!(request(&mut rt, "start").is_err());
            assert!(!rt.running("echo-tui"));
            rt.shutdown()?;
        }
    }
    Ok(())
}
#[test]
#[ignore = "requires pinned catalog download"]
fn catalog_echo_terminal() -> anyhow::Result<()> {
    let mut m: Value =
        serde_json::from_slice(include_bytes!("../../../services/echo-tui/service.json"))?;
    let pin = "1ef3c0e61e7450d3eadfbbb62e87ecd50693b964b82e304fae014ce93425b078";
    assert_eq!(m["artifact"]["source"]["tag"], "2026.10.28-75d046b");
    m["artifact"]["platforms"]["linux"]["sha256"] = json!(pin);
    let dir = tempfile::tempdir()?;
    let mut rt = open(dir.path(), &m)?;
    assert_eq!(request(&mut rt, "install")?["sha256"], pin);
    let data = dir
        .path()
        .join("workspace/.service-lasso/native-state/services/run/echo-tui")
        .join(&rt.inventory.digest)
        .join("runtime");
    let mut previous = None;
    for action in ["start", "restart"] {
        assert_eq!(request(&mut rt, action)?["healthy"], true);
        let h = rt.attach_terminal("echo-tui")?;
        screen(&mut rt, &h, "echo")?;
        rt.resize_terminal(&h, 32, 110)?;
        rt.input_terminal(&h, b"r")?;
        use std::os::unix::fs::MetadataExt;
        let db = data.join("echo.sqlite");
        let identity = fs::metadata(&db)?.ino();
        if let Some(first) = previous {
            assert_eq!(first, identity);
        }
        previous = Some(identity);
        assert!(fs::read(&db)?.starts_with(b"SQLite format 3\0"));
        assert!(data.join("state.json").is_file());
    }
    rt.shutdown()?;
    Ok(())
}
#[test]
fn supervisor_loss_reacquires_pty_without_adopting_pid() -> anyhow::Result<()> {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    let dir = tempfile::tempdir()?;
    open(dir.path(), &fixture())?.shutdown()?;
    let mut owner = Command::new(env!("CARGO_BIN_EXE_lasso-native"))
        .arg("supervise")
        .arg(dir.path().join("workspace"))
        .arg(dir.path().join("services"))
        .arg(tool("custodian"))
        .env_clear()
        .env("PATH", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = owner.stdin.take().unwrap();
    let mut lines = BufReader::new(owner.stdout.take().unwrap()).lines();
    let mut receive =
        || -> anyhow::Result<Value> { Ok(serde_json::from_str(&lines.next().unwrap()?)?) };
    let generation = receive()?["generation"].clone();
    writeln!(
        input,
        "{}",
        json!({"action":"start","generation":generation,"serviceId":"echo-tui"})
    )?;
    let result = receive()?;
    owner.kill()?;
    owner.wait()?;
    assert_eq!(result["ok"], true);
    let mut rt = open(dir.path(), &fixture())?;
    let status = request(&mut rt, "status")?;
    assert_eq!(status["healthy"], true);
    assert_ne!(status["pid"], result["result"]["pid"]);
    let h = rt.attach_terminal("echo-tui")?;
    screen(&mut rt, &h, "size=30x100")?;
    rt.shutdown()
}

#[test]
fn v2_terminal_cannot_inherit_same_bytes_replaced_service_root() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let value = fixture();
    let mut rt = open(dir.path(), &value)?;
    request(&mut rt, "start")?;
    let handle = rt.attach_terminal("echo-tui")?;
    screen(&mut rt, &handle, "size=30x100")?;
    rt.verify_terminal_source(&handle)?;
    let root = dir.path().join("services/echo-tui");
    fs::rename(&root, root.with_file_name("retired"))?;
    fs::create_dir(&root)?;
    fs::write(root.join("service.json"), serde_json::to_vec(&value)?)?;
    assert!(rt.verify_terminal_source(&handle).is_err());
    assert!(rt.read_terminal_v2(&handle).is_err());
    assert!(rt.input_terminal_v2(&handle, b"must-not-arrive\n").is_err());
    assert!(rt.resize_terminal_v2(&handle, 40, 120).is_err());
    let private = rt.read_terminal(&handle)?;
    assert!(
        private.running && !String::from_utf8_lossy(&private.bytes).contains("must-not-arrive")
    );
    rt.shutdown()?;
    Ok(())
}
