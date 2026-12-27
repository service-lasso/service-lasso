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
fn v2_closed_tail_is_private_and_cannot_control_or_follow_a_new_launch() -> anyhow::Result<()> {
    for natural in [false, true] {
        let dir = tempfile::tempdir()?;
        let ready = dir.path().join("tail-ready");
        let mut declaration = fixture();
        declaration["env"] = json!({"PTY_TAIL_READY":ready});
        let mut rt = open(dir.path(), &declaration)?;
        request(&mut rt, "start")?;
        let handle = rt.attach_terminal("echo-tui")?;
        rt.read_terminal_v2(&handle)?;
        rt.input_terminal_v2(&handle, if natural { b"finish\n" } else { b"tail\n" })?;
        let deadline = Instant::now() + Duration::from_secs(4);
        while !ready.exists() || (natural && request(&mut rt, "status")?["running"] == true) {
            anyhow::ensure!(Instant::now() < deadline, "child tail deadline");
            thread::sleep(Duration::from_millis(5));
        }
        if natural {
            rt.tick()?;
        } else {
            request(&mut rt, "stop")?;
        }
        let tail = rt.read_terminal_v2(&handle)?;
        assert!(!tail.running && tail.dropped == 0);
        assert!(String::from_utf8_lossy(&tail.bytes).contains("private-final-tail-witness"));
        assert!(rt.read_terminal_v2(&handle)?.bytes.is_empty());
        assert!(rt.read_terminal(&handle).is_err());
        assert!(rt.input_terminal_v2(&handle, b"refused\n").is_err());
        assert!(rt.resize_terminal_v2(&handle, 20, 20).is_err());
        assert!(!serde_json::to_string(rt.audit())?.contains("private-final-tail-witness"));
        request(&mut rt, "start")?;
        assert!(rt.read_terminal_v2(&handle).is_err());
        rt.shutdown()?;
        assert!(
            !fs::read_to_string(
                dir.path()
                    .join("workspace/.service-lasso/native-state/state.json")
            )?
            .contains("private-final-tail-witness")
        );
    }
    Ok(())
}
#[test]
fn v2_closed_capture_is_destroyed_on_source_drift_and_shutdown() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut rt = open(dir.path(), &fixture())?;
    request(&mut rt, "start")?;
    let handle = rt.attach_terminal("echo-tui")?;
    rt.read_terminal_v2(&handle)?;
    request(&mut rt, "stop")?;
    let source = dir.path().join("services/echo-tui");
    let retained = dir.path().join("original-source");
    fs::rename(&source, &retained)?;
    fs::create_dir(&source)?;
    fs::copy(retained.join("service.json"), source.join("service.json"))?;
    assert!(rt.read_terminal_v2(&handle).is_err());
    fs::remove_dir_all(&source)?;
    fs::rename(&retained, &source)?;
    assert!(rt.read_terminal_v2(&handle).is_err());
    request(&mut rt, "start")?;
    let fresh = rt.attach_terminal("echo-tui")?;
    rt.read_terminal_v2(&fresh)?;
    rt.shutdown()?;
    assert!(rt.read_terminal_v2(&fresh).is_err());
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

#[test]
fn terminal_request_audit_contains_counts_and_no_input_or_command_receipt() -> anyhow::Result<()> {
    use lasso_native::runtime::terminal::TerminalAuditRequest;
    let dir = tempfile::tempdir()?;
    let mut rt = open(dir.path(), &fixture())?;
    request(&mut rt, "start")?;
    let handle = rt.attach_terminal("echo-tui")?;
    screen(&mut rt, &handle, "size=30x100")?;
    let payload = b"private-v2-audit-canary\n";
    rt.record_terminal_request(
        &handle,
        &"a".repeat(32),
        TerminalAuditRequest::Input(payload.len()),
    )?;
    assert_eq!(
        rt.audit().back().unwrap()["metadata"],
        json!({"byteLength":payload.len()})
    );
    rt.input_terminal_v2(&handle, payload)?;
    screen(&mut rt, &handle, "private-v2-audit-canary")?;
    let revision = rt.revision();
    assert!(
        rt.record_terminal_request(&handle, "not-a-request-id", TerminalAuditRequest::Attach)
            .is_err()
    );
    assert_eq!(rt.revision(), revision);
    let state = fs::read_to_string(
        dir.path()
            .join("workspace/.service-lasso/native-state/state.json"),
    )?;
    assert!(
        !state.contains("private-v2-audit-canary")
            && !state.contains("dataBase64")
            && !state.contains("controllerToken")
    );
    let data: Value = serde_json::from_str(&state)?;
    assert!(
        data["documents"]["lifecycle-v1"]["receipts"]
            .as_object()
            .unwrap()
            .is_empty()
    );
    rt.shutdown()?;
    Ok(())
}

#[test]
fn v2_incomplete_input_is_typed_uncertain_but_preflight_denial_is_not() -> anyhow::Result<()> {
    use lasso_native::runtime::terminal::TerminalInputAttempted;
    let dir = tempfile::tempdir()?;
    let mut rt = open(dir.path(), &fixture())?;
    request(&mut rt, "start")?;
    let handle = rt.attach_terminal("echo-tui")?;
    screen(&mut rt, &handle, "size=30x100")?;
    let invalid = rt.input_terminal_v2(&handle, &[0; 48_001]).unwrap_err();
    assert!(!invalid.is::<TerminalInputAttempted>());
    rt.input_terminal(&handle, b"pause\n")?;
    screen(&mut rt, &handle, "paused")?;
    let failed = rt
        .input_terminal_v2(&handle, &vec![b'x'; 48_000])
        .unwrap_err();
    assert!(failed.is::<TerminalInputAttempted>());
    rt.verify_terminal_source(&handle)?;
    assert!(rt.read_terminal(&handle)?.running);
    rt.shutdown()?;
    Ok(())
}

#[test]
fn terminal_late_authority_refusal_precedes_audit_input_and_resize() -> anyhow::Result<()> {
    use lasso_native::runtime::terminal::{TerminalAuditRequest, TerminalInputAttempted};
    let dir = tempfile::tempdir()?;
    let mut rt = open(dir.path(), &fixture())?;
    request(&mut rt, "start")?;
    let handle = rt.attach_terminal("echo-tui")?;
    screen(&mut rt, &handle, "size=30x100")?;
    let revision = rt.revision();
    assert!(
        rt.record_terminal_request_checked(
            &handle,
            &"b".repeat(32),
            TerminalAuditRequest::Attach,
            &|| false
        )
        .is_err()
    );
    assert_eq!(rt.revision(), revision);
    let denied = rt
        .input_terminal_v2_checked(&handle, b"never-forward-this\n", &|| false)
        .unwrap_err();
    assert!(!denied.is::<TerminalInputAttempted>());
    assert!(
        rt.resize_terminal_v2_checked(&handle, 44, 120, &|| false)
            .is_err()
    );
    let captured = rt.read_terminal(&handle)?;
    assert!(!String::from_utf8_lossy(&captured.bytes).contains("never-forward-this"));
    rt.input_terminal(&handle, b"size\n")?;
    let end = Instant::now() + Duration::from_secs(4);
    let mut observed = Vec::new();
    loop {
        let next = rt.read_terminal(&handle)?;
        observed.extend(next.bytes);
        if String::from_utf8_lossy(&observed).contains("accepted=size") {
            break;
        }
        assert!(
            Instant::now() < end,
            "positive input acknowledgement missing"
        );
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!String::from_utf8_lossy(&observed).contains("never-forward-this"));
    assert!(String::from_utf8_lossy(&observed).contains("size=30x100"));
    rt.shutdown()?;
    Ok(())
}
