use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};
const ADMIN: &str = "isolated-test-owner-00000000000000000000";
const OBSERVER: &str = "isolated-test-observer-00000000000000000";
fn tool(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_BIN_EXE_lasso-gateway")).with_file_name(format!(
        "lasso-process-{name}{}",
        std::env::consts::EXE_SUFFIX
    ))
}
#[test]
fn native_gateway_ownership_authorization_and_replay() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    let services = dir.path().join("services");
    fs::create_dir_all(services.join("demo")).unwrap();
    fs::write(services.join("demo/service.json"),json!({"id":"demo","name":"Demo","executable":tool("fixture"),"args":["sleep"],"env":{"SENSITIVE":"do-not-project-this"}}).to_string()).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lasso-gateway"));
    cmd.env_clear()
        .env("PATH", "")
        .env("SERVICE_LASSO_API_TOKEN", ADMIN)
        .env("LASSO_OBSERVER_TOKEN", OBSERVER);
    #[cfg(windows)]
    cmd.env("SystemRoot", std::env::var_os("SystemRoot").unwrap());
    let mut child = cmd
        .arg(root)
        .arg(services)
        .arg(tool("custodian"))
        .arg(env!("CARGO_BIN_EXE_lasso-api"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut events = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    events.read_line(&mut line).unwrap();
    let ready: Value = serde_json::from_str(&line).unwrap();
    let address = ready["api"]
        .as_str()
        .unwrap()
        .strip_prefix("http://127.0.0.1:")
        .unwrap();
    let host = format!("127.0.0.1:{}", address.parse::<u16>().unwrap());
    let request = |path: &str, token: &str, extra: &str, body: &str, status: u16| {
        let mut socket = TcpStream::connect(&host).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let verb = if body.is_empty() { "GET" } else { "POST" };
        write!(socket,"{verb} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAuthorization: Bearer {token}\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
        let mut out = String::new();
        socket.read_to_string(&mut out).unwrap();
        for hidden in [ADMIN, OBSERVER, "do-not-project-this"] {
            assert!(!out.contains(hidden));
        }
        assert!(out.starts_with(&format!("HTTP/1.1 {status} ")), "{out}");
        serde_json::from_str::<Value>(out.split_once("\r\n\r\n").unwrap().1).unwrap()
    };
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
    let first = request(start, ADMIN, "", confirm, 200);
    let key = "Idempotency-Key: guarded-restart\r\n";
    let restart = "/api/services/demo/restart";
    let result = request(restart, ADMIN, key, confirm, 200);
    assert!(result["state"]["pid"].is_number());
    assert_ne!(first["state"]["pid"], result["state"]["pid"]);
    assert_eq!(request(restart, ADMIN, key, confirm, 200), result);
    request("/api/services/demo/stop", ADMIN, key, confirm, 409);
    request("/api/services/demo/stop", ADMIN, "", confirm, 200);
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
}
