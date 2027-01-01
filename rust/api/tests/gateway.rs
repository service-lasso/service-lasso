use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};
#[cfg(windows)]
#[path = "support/certificate_private.rs"]
mod certificate_private;
const ADMIN: &str = "isolated-test-owner-00000000000000000000";
const OBSERVER: &str = "isolated-test-observer-00000000000000000";
fn tool(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_BIN_EXE_lasso-gateway")).with_file_name(format!(
        "lasso-process-{name}{}",
        std::env::consts::EXE_SUFFIX
    ))
}
struct Owner {
    child: std::process::Child,
    root: Option<tempfile::TempDir>,
}
impl Owner {
    fn close(&mut self) -> bool {
        drop(self.child.stdin.take());
        for _ in 0..500 {
            match self.child.try_wait() {
                Ok(Some(status)) => return status.success(),
                Err(_) => return false,
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        let _ = self.child.kill();
        for _ in 0..100 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20))
        }
        false
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        if !self.close()
            && let Some(root) = self.root.take()
        {
            eprintln!("Unconfirmed shutdown, retained {:?}", root.keep());
        }
    }
}
#[test]
fn native_gateway_ownership_authorization_and_replay() {
    exercise(false)
}
#[test]
fn full_workspace_refuses_operation_and_keeps_service() {
    exercise(true)
}
fn exercise(near_limit: bool) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    let mut ws = lasso_state::create_private_workspace(&root).unwrap();
    if near_limit {
        ws.commit(
            ws.generation().unwrap(),
            vec![lasso_state::Change::put(
                "existing",
                json!(vec!["x".repeat(3950); 64]),
            )],
        )
        .unwrap();
    }
    drop(ws);
    let services = dir.path().join("services");
    fs::create_dir_all(services.join("demo")).unwrap();
    fs::write(services.join("demo/service.json"),json!({"id":"demo","name":"Demo","depend_on":["db"],"executable":tool("fixture"),"args":["capture"],"env":{"SENSITIVE":"do-not-project-this"}}).to_string()).unwrap();
    fs::create_dir_all(services.join("db")).unwrap();
    fs::write(
        services.join("db/service.json"),
        json!({"id":"db","name":"DB","executable":tool("fixture"),"args":["sleep"]}).to_string(),
    )
    .unwrap();
    let (mut owner, host) = launch(dir);
    let request = |path: &str, token: &str, extra: &str, body: &str, status: u16| {
        send(&host, path, token, extra, body, status)
    };
    let settings = "/api/runtime/settings/startup";
    request(settings, "unknown", "", "", 401);
    for role in [ADMIN, OBSERVER] {
        assert_eq!(
            request(settings, role, "", "", 200),
            json!({"startup":{"schema":"service-lasso.runtime-startup-settings.v1","autostart":false}})
        );
    }
    request(settings, ADMIN, "", r#"{"autostart":true}"#, 405);
    if near_limit {
        request(
            "/api/runtime/auth/local",
            "",
            "",
            &json!({"method":"token","token":ADMIN}).to_string(),
            503,
        );
    }
    let start = "/api/services/demo/start";
    let confirm = r#"{"confirm":true}"#;
    request(start, "unknown", "", confirm, 401);
    request(start, OBSERVER, "", confirm, 403);
    request(
        start,
        ADMIN,
        "Origin: https://example.invalid\r\n",
        confirm,
        403,
    );
    request(
        start,
        ADMIN,
        "Authorization: Bearer other\r\n",
        confirm,
        401,
    );
    request(start, ADMIN, "", r#"{"confirm":false,"confirm":true}"#, 400);
    request(start, ADMIN, "", "{}", 400);
    assert_eq!(
        request("/api/services", OBSERVER, "", "", 200)["services"][0]["lifecycle"]["running"],
        false
    );
    let stopped = "/api/operator/v2/services/demo/logs";
    request(&format!("{stopped}?stream=declared"), ADMIN, "", "", 409);
    request(
        &format!("{stopped}?stream=stdout&stream=stderr"),
        ADMIN,
        "",
        "",
        400,
    );
    request(&format!("{stopped}?invalid=1"), ADMIN, "", "", 400);
    request(stopped, ADMIN, "", "", 503);
    let samples = "/api/operator/v2/resource-samples?serviceId=demo";
    request(samples, "invalid", "", "", 401);
    request(&format!("{samples}&serviceId=demo"), OBSERVER, "", "", 400);
    request(&format!("{samples}&pid=1"), ADMIN, "", "", 400);
    request(&format!("{samples}&serviceId=missing"), ADMIN, "", "", 400);
    if cfg!(target_os = "linux") {
        assert!(request(samples, OBSERVER, "", "", 200)["data"]["rows"][0]["root"].is_null());
    } else {
        request(samples, OBSERVER, "", "", 503);
    }
    let first = request(start, ADMIN, "", confirm, 200);
    if cfg!(target_os = "linux") {
        let sample = request(samples, OBSERVER, "", "", 200);
        let data = &sample["data"];
        assert_eq!(data["rows"][0]["serviceId"], "demo");
        assert!(data["rows"][0]["root"]["rssKiB"].as_u64().unwrap() > 0);
        assert!(data["cpu"]["totalMs"].is_u64());
        assert!(data["totalBytes"].as_u64().unwrap() > 0);
        assert!(!sample.to_string().contains("pid"));
        assert_eq!(
            request(samples, ADMIN, "", "", 200)["data"]["rows"][0]["root"]["epoch"],
            data["rows"][0]["root"]["epoch"]
        );
    }

    let logs = "/api/operator/v2/services/demo/logs";
    request(logs, OBSERVER, "", "", 403);
    request(&format!("{logs}?limit=1&limit=2"), ADMIN, "", "", 400);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let page = loop {
        let v = request(logs, ADMIN, "", "", 200);
        if v["data"]["rows"].as_array().unwrap().len() == 3 {
            break v;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(
        page["data"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["text"] == "split output")
    );
    let stderr = request(
        &format!("{logs}?stream=stderr&search=diag"),
        ADMIN,
        "",
        "",
        200,
    );
    assert_eq!(stderr["data"]["rows"][0]["text"], "diagnostic");
    let first_page = request(&format!("{logs}?limit=1"), ADMIN, "", "", 200);
    let cursor = first_page["data"]["nextCursor"].as_str().unwrap();
    let next = request(
        &format!("{logs}?limit=1&cursor={cursor}"),
        ADMIN,
        "",
        "",
        200,
    );
    assert_eq!(next["data"]["snapshotId"], first_page["data"]["snapshotId"]);
    assert_ne!(next["data"]["rows"], first_page["data"]["rows"]);
    request(
        &format!("{logs}?stream=stderr&cursor={cursor}"),
        ADMIN,
        "",
        "",
        410,
    );
    let dashboard = request("/api/dashboard", OBSERVER, "", "", 200);
    assert_eq!(dashboard["summary"]["servicesRunning"], 2);
    let detail = request("/api/dashboard/services/demo", OBSERVER, "", "", 200);
    assert_eq!(detail["service"]["dependencies"][0]["id"], "db");
    assert_eq!(
        detail["service"]["runtimeHealth"]["pid"],
        first["state"]["pid"]
    );
    request("/api/dashboard/services", "invalid", "", "", 401);
    let key = "Idempotency-Key: guarded-restart\r\n";
    let restart = "/api/services/demo/restart";
    let result = request(restart, ADMIN, key, confirm, 200);
    assert!(result["state"]["pid"].is_number());
    assert_ne!(first["state"]["pid"], result["state"]["pid"]);
    assert_eq!(request(restart, ADMIN, key, confirm, 200), result);
    request("/api/services/demo/stop", ADMIN, key, confirm, 409);
    request("/api/services/demo/stop", ADMIN, "", confirm, 200);
    let stable =
        near_limit.then(|| request(start, ADMIN, "", confirm, 200)["state"]["pid"].clone());
    let base = "/api/operator/v2/services/demo";
    let grant = request(
        &format!("{base}/lifecycle-availability"),
        ADMIN,
        "",
        "",
        200,
    );
    let rev = &grant["data"]["definitionRevision"];
    let preview = format!("{base}/preview");
    let execute = format!("{base}/execute");
    let body=json!({"actionId":"service_start","definitionRevision":rev,"expectedRevision":rev,"input":{}}).to_string();
    request(&preview, OBSERVER, "", &body, 403);
    let plan = request(&preview, ADMIN, "", &body, 200)["data"].clone();
    assert_eq!(plan["targets"], json!(["db", "demo"]));
    assert_eq!(plan["effects"], json!(["start_runtime"]));
    let nonce = plan["confirmation"]["phraseKey"]
        .as_str()
        .unwrap()
        .strip_prefix("confirm service-start ")
        .unwrap();
    assert_eq!(nonce.len(), 32);
    assert!(
        nonce
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    );
    let mut submission = json!({"planId":plan["planId"],"confirmationId":plan["confirmation"]["id"],"confirmationResponse":"wrong","expectedRevision":rev,"idempotencyKey":"operator-test-request"});
    request(&execute, ADMIN, "", &submission.to_string(), 409);
    submission["confirmationResponse"] = plan["confirmation"]["phraseKey"].clone();
    let submit = |s: &Value, status| {
        request(&execute, ADMIN, "", &s.to_string(), status)["data"]["operation"].clone()
    };
    if let Some(pid) = stable {
        let response = request(&execute, ADMIN, "", &submission.to_string(), 409);
        assert_eq!(response["error"], "operation_capacity");
        assert_eq!(
            request("/api/dashboard/services/demo", OBSERVER, "", "", 200)["service"]["runtimeHealth"]
                ["pid"],
            pid
        );
        request("/api/services/demo/stop", ADMIN, "", confirm, 200);
        assert!(owner.close());
        assert!(
            lasso_state::Workspace::open(&root)
                .unwrap()
                .read("operator-operations-v1")
                .unwrap()
                .is_none()
        );
        return;
    }
    let operation = submit(&submission, 200);
    assert_eq!(operation["status"], "succeeded");
    assert_eq!(submit(&submission, 200), operation);
    let path = format!(
        "/api/operator/v2/operations/{}",
        operation["operationId"].as_str().unwrap()
    );
    assert_eq!(
        request(&path, ADMIN, "", "", 200)["data"]["operation"],
        operation
    );
    assert_eq!(
        request(&format!("{path}/cancel"), ADMIN, "", "{}", 200)["data"]["status"],
        "too_late"
    );
    submission["idempotencyKey"] = json!("fresh-request");
    submit(&submission, 409);
    request("/api/services/demo/stop", ADMIN, "", confirm, 200);
    assert!(owner.close());
    let lease = lasso_state::Workspace::open(&root).unwrap();
    let ledger = lease.read("operator-operations-v1").unwrap().unwrap();
    let record = ledger.as_object().unwrap().values().next().unwrap();
    assert_eq!(record["confirmed_targets"], json!(["db", "demo"]));
    assert_eq!(record["operation"]["targets"], json!(["demo"]));
    assert_eq!(record["operation"], operation);
    // Expire only this disposable terminal record under the real workspace lease.
    let mut ledger = ledger;
    let (key, record) = ledger.as_object_mut().unwrap().iter_mut().next().unwrap();
    let key = key.clone();
    let op = &mut record["operation"];
    for field in ["createdAt", "updatedAt", "expiresAt"] {
        op[field] = json!("2020-01-01T00:00:00.000Z");
    }
    let mut lease = lease;
    lease
        .commit(
            lease.generation().unwrap(),
            vec![lasso_state::Change::put("operator-operations-v1", ledger)],
        )
        .unwrap();
    drop(lease);
    let (mut reopened, host) = launch(owner.root.take().unwrap());
    submission["idempotencyKey"] = json!("operator-test-request");
    let replay = send(&host, &execute, ADMIN, "", &submission.to_string(), 409);
    assert_eq!(replay["error"], "operation_archived");
    assert_eq!(
        send(&host, "/api/services", OBSERVER, "", "", 200)["services"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == "demo")
            .unwrap()["lifecycle"]["running"],
        false
    );
    assert!(reopened.close());
    let lease = lasso_state::Workspace::open(&root).unwrap();
    let index = lease.read("lifecycle-v1").unwrap().unwrap()["retired_segments"].clone();
    let bytes = lease.read_receipts(index[0].as_str().unwrap()).unwrap();
    let archive: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        archive[&key]["operator"]["operation"]["status"],
        "succeeded"
    );
    assert!(archive[&key]["lifecycle"]["outcome"].is_string());
    assert_eq!(
        lease.read("operator-operations-v1").unwrap().unwrap(),
        json!({})
    );
    assert!(
        lease.read("lifecycle-v1").unwrap().unwrap()["receipts"]
            .get(&key)
            .is_none()
    );
}

#[test]
fn native_certificate_inventory_http_contract() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().join("workspace");
    drop(lasso_state::create_private_workspace(&workspace).unwrap());
    let provider = dir.path().join("services/@localcert");
    #[cfg(windows)]
    let fixture = {
        let anchor = dir.path().join("fixture-anchor");
        let owner = lasso_state::create_private_workspace(&anchor).unwrap();
        let fixture = certificate_private::Fixture::new(&anchor).unwrap();
        drop(fixture.directory(&dir.path().join("services")).unwrap());
        drop(fixture.directory(&provider).unwrap());
        drop(fixture.directory(&provider.join("data")).unwrap());
        assert!(fixture.directory(&provider).is_err());
        (owner, fixture)
    };
    #[cfg(not(windows))]
    fs::create_dir_all(provider.join("data")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&provider, fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(provider.join("data"), fs::Permissions::from_mode(0o700)).unwrap();
    }
    fs::write(provider.join("service.json"), json!({"id":"@localcert","name":"Local certificates","executable":tool("fixture"),"args":["sleep"]}).to_string()).unwrap();
    #[cfg(not(windows))]
    fs::write(
        provider.join("data/mkcert.pem"),
        include_bytes!("fixtures/operator-certificate.pem"),
    )
    .unwrap();
    #[cfg(windows)]
    {
        let path = provider.join("data/mkcert.pem");
        fixture
            .1
            .file(&path, include_bytes!("fixtures/operator-certificate.pem"))
            .unwrap();
        assert!(fixture.1.file(&path, b"changed").is_err());
        assert_eq!(
            fs::read(&path).unwrap(),
            include_bytes!("fixtures/operator-certificate.pem")
        );
    }
    #[cfg(unix)]
    fs::set_permissions(
        provider.join("data/mkcert.pem"),
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )
    .unwrap();
    match lasso_state::CertificateKind::Leaf.inspect(&provider, |_| Some(())) {
        Ok(()) => {}
        Err(lasso_state::Error::Owner) => panic!("generated certificate fixture owner unavailable"),
        Err(_) => panic!("generated certificate fixture reader unavailable"),
    }
    #[cfg(windows)]
    drop(fixture);
    let (mut owner, host) = launch(dir);
    let path = "/api/operator/v2/certificates";
    send(&host, path, "", "", "", 401);
    send(&host, &format!("{path}?unexpected=1"), ADMIN, "", "", 400);
    for role in [ADMIN, OBSERVER] {
        let result = send(&host, path, role, "", "", 200);
        assert_eq!(result["contractVersion"], "service-lasso-operator.v2");
        let rows = result["data"]["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0]["status"], "unavailable");
        assert_eq!(rows[1]["status"], "unavailable");
        assert_eq!(rows[0].as_object().unwrap().len(), 4);
    }
    let v1 = send(&host, "/api/v1/trust/certificates", ADMIN, "", "", 200);
    assert!(v1["certificates"].is_array());
    let services = send(&host, "/api/v1/trust/services", ADMIN, "", "", 200);
    assert!(services["services"].is_array());
    assert!(owner.close());
}

fn launch(dir: tempfile::TempDir) -> (Owner, String) {
    let root = dir.path().join("workspace");
    let services = dir.path().join("services");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lasso-gateway"));
    cmd.env_clear()
        .env("PATH", "")
        .env("SERVICE_LASSO_API_TOKEN", ADMIN)
        .env("LASSO_OBSERVER_TOKEN", OBSERVER);
    #[cfg(windows)]
    cmd.env("SystemRoot", std::env::var_os("SystemRoot").unwrap());
    let child = cmd
        .arg(&root)
        .arg(services)
        .arg(tool("custodian"))
        .arg(env!("CARGO_BIN_EXE_lasso-api"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut owner = Owner {
        child,
        root: Some(dir),
    };
    let output = owner.child.stdout.take().unwrap();
    let (send, recv) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut events = BufReader::new(output);
        loop {
            let mut line = String::new();
            if !matches!(events.by_ref().take(8192).read_line(&mut line), Ok(1..)) {
                return;
            }
            let _ = send.try_send(line);
        }
    });
    let line = recv.recv_timeout(Duration::from_secs(15)).unwrap();
    let ready: Value = serde_json::from_str(&line).unwrap();
    let address = ready["api"]
        .as_str()
        .unwrap()
        .strip_prefix("http://127.0.0.1:")
        .unwrap();
    let host = format!("127.0.0.1:{}", address.parse::<u16>().unwrap());
    (owner, host)
}
fn send(host: &str, path: &str, token: &str, extra: &str, body: &str, status: u16) -> Value {
    let mut socket = TcpStream::connect(host).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let verb = if body.is_empty() { "GET" } else { "POST" };
    let auth = if token.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {token}\r\n")
    };
    write!(socket,"{verb} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{auth}{extra}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
    let mut out = String::new();
    socket.read_to_string(&mut out).unwrap_or_else(|error| {
        let route = match path.split('?').next().unwrap_or_default() {
            "/api/runtime/settings/startup" => "startup-settings",
            "/api/runtime/auth/local" => "local-auth",
            "/api/services/demo/start" => "service-start",
            "/api/services" => "services-read",
            "/api/operator/v2/services/demo/logs" => "service-logs",
            _ => "other",
        };
        panic!(
            "gateway response read failed: route={route} verb={verb} expected={status} kind={:?}",
            error.kind()
        )
    });
    if path == "/api/runtime/settings/startup" && status == 200 {
        assert!(
            out.to_ascii_lowercase()
                .contains("\r\ncache-control: no-store\r\n")
        );
    }
    for hidden in [ADMIN, OBSERVER, "do-not-project-this"] {
        assert!(!out.contains(hidden));
    }
    assert!(out.starts_with(&format!("HTTP/1.1 {status} ")), "{out}");
    serde_json::from_str::<Value>(out.split_once("\r\n\r\n").unwrap().1).unwrap()
}
#[path = "gateway/configure.rs"]
mod configure;

#[test]
fn durable_login_audit_and_volatile_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    let demo = dir.path().join("services/demo");
    fs::create_dir_all(&demo).unwrap();
    fs::write(
        demo.join("service.json"),
        json!({"id":"demo","name":"Demo","executable":tool("fixture"),"args":["sleep"]})
            .to_string(),
    )
    .unwrap();
    let (mut owner, host) = launch(dir);
    let login = |token: &str, code| {
        send(
            &host,
            "/api/runtime/auth/local",
            "",
            "",
            &json!({"method":"token","token":token}).to_string(),
            code,
        )
    };
    login("   ", 400);
    let bad = "never-record-this-request";
    for _ in 0..33 {
        login(bad, 401);
    }
    let observer = login(OBSERVER, 200);
    assert_eq!(observer["auth"]["actor"]["actorId"], "local-observer-token");
    let session = observer["session"]["token"].as_str().unwrap();
    send(&host, "/api/runtime/auth/logout", session, "", "{}", 200);
    send(&host, "/api/runtime/auth/logout", session, "", "{}", 401);
    let admin = login(ADMIN, 200);
    let active = admin["session"]["token"].as_str().unwrap();
    assert!(owner.close());
    {
        let ws = lasso_state::Workspace::open(&root).unwrap();
        let state = ws.read("lifecycle-v1").unwrap().unwrap();
        for secret in [bad, ADMIN, OBSERVER, session, active] {
            assert!(!state.to_string().contains(secret));
        }
        let j = &state["login_audit"];
        assert_eq!(j["retired_denied"], 16);
        assert_eq!(j["accepted"], 2);
        assert_eq!(j["denied"], 33);
        assert_eq!(j["blocks"][0].as_array().unwrap().len(), 16);
        assert_eq!(j["blocks"][1].as_array().unwrap().len(), 3);
        assert!(
            j["blocks"][1][0]
                .as_str()
                .unwrap()
                .contains("auth.local.denied")
        );
        assert!(
            j["blocks"][1][1]
                .as_str()
                .unwrap()
                .contains("auth.local.accepted")
        );
    }
    let (mut reopened, host) = launch(owner.root.take().unwrap());
    send(&host, "/api/runtime/auth/logout", active, "", "{}", 401);
    send(
        &host,
        "/api/runtime/auth/local",
        "",
        "",
        &json!({"method":"token","token":ADMIN}).to_string(),
        200,
    );
    assert!(reopened.close());
    let ws = lasso_state::Workspace::open(&root).unwrap();
    assert_eq!(
        ws.read("lifecycle-v1").unwrap().unwrap()["login_audit"]["accepted"],
        3
    );
}
