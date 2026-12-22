use lasso_engine_prototype::Request;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Command, Stdio},
};
fn request(services: Value) -> Request {
    serde_json::from_value(json!({"schemaVersion":"service-lasso-rust-snapshot.v1","platform":"linux","arch":"arm64","services":services})).unwrap()
}
#[test]
fn dependency_failures_and_platform_boundaries() {
    let missing = request(json!([{"id":"web","name":"Web","depend_on":["missing"]}]));
    assert_eq!(
        missing.plan()["globalStartupOrder"]["error"],
        "Unknown service id: missing"
    );
    let cycle = request(
        json!([{"id":"a","name":"A","depend_on":["b"]},{"id":"b","name":"B","depend_on":["a"]}]),
    );
    assert!(
        cycle.plan()["globalStartupOrder"]["error"]
            .as_str()
            .unwrap()
            .contains("cycle")
    );
    let exact = request(
        json!([{"id":"a","name":"A","artifact":{"platforms":{"linux-arm64":null,"linux":{}}}},{"id":"b","name":"B","artifact":{"platforms":{"linux-x64":{}}}}]),
    );
    assert_eq!(exact.plan()["platforms"]["ok"][0]["selection"], Value::Null);
    assert_eq!(exact.plan()["platforms"]["ok"][1]["selection"], Value::Null);
    let providers = request(
        json!([{"id":"db","name":"DB","provides":{"db":"2"},"enabled":false},{"id":"web","name":"Web","requires":{"db":">=1"}}]),
    );
    assert!(
        providers.plan()["edges"]["error"]
            .as_str()
            .unwrap()
            .starts_with("No installed provider")
    );
}
fn http(api: &str, method: &str, path: &str, auth: bool) -> (u16, Value) {
    let mut s = TcpStream::connect(api.strip_prefix("http://").unwrap()).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\n{}Connection: close\r\n\r\n",
        if auth {
            "x-service-lasso-admin-token: fixture-only\r\n"
        } else {
            ""
        }
    )
    .unwrap();
    let mut reply = String::new();
    s.read_to_string(&mut reply).unwrap();
    let (head, body) = reply.split_once("\r\n\r\n").unwrap();
    (
        head.split_whitespace().nth(1).unwrap().parse().unwrap(),
        serde_json::from_str(body).unwrap(),
    )
}
#[test]
fn actual_loopback_auth_pages_graph_and_denials() {
    let path = std::env::temp_dir().join(format!("lasso-engine-test-{}.json", std::process::id()));
    std::fs::write(&path,json!({"schemaVersion":"service-lasso-rust-snapshot.v1","services":[{"id":"@db","name":"DB"},{"id":"web","name":"Web","depend_on":["@db"]}],"platform":"linux","arch":"x64"}).to_string()).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_lasso-engine-prototype"))
        .args(["serve", path.to_str().unwrap()])
        .env("LASSO_PROTOTYPE_TOKEN", "fixture-only")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let ready: Value = serde_json::from_str(&line).unwrap();
    let api = ready["api"].as_str().unwrap();
    let checks = std::panic::catch_unwind(|| {
        let mut partial = TcpStream::connect(api.strip_prefix("http://").unwrap()).unwrap();
        partial.write_all(b"GET /").unwrap();
        let trickle = std::thread::spawn(move || {
            for _ in 0..10 {
                std::thread::sleep(std::time::Duration::from_millis(300));
                if partial.write_all(b"x").is_err() {
                    break;
                }
            }
        });
        std::thread::sleep(std::time::Duration::from_millis(100));
        let deadline_start = std::time::Instant::now();
        assert_eq!(http(api, "GET", "/api/operator/v2/services", true).0, 200);
        assert!(
            deadline_start.elapsed() < std::time::Duration::from_millis(3500),
            "partial client blocked the next read past the absolute deadline"
        );
        trickle.join().unwrap();
        let (_, runtime) = http(
            api,
            "GET",
            "/api/operator/v2/stack-runtime?serviceId=%40db",
            true,
        );
        assert_eq!(runtime["data"]["rows"][0]["serviceId"], "@db");
        assert_eq!(http(api, "GET", "/api/operator/v2/services", false).0, 401);
        assert_eq!(
            http(api, "POST", "/api/operator/v2/services/web/start", true).0,
            405
        );
        let (_, p) = http(api, "GET", "/api/operator/v2/services?limit=1", true);
        assert_eq!(p["data"]["rows"][0]["serviceId"], "@db");
        assert_eq!(p["data"]["rows"][0]["running"], "unknown");
        assert_eq!(p["data"]["nextCursor"], "p-1");
        let (_, p) = http(
            api,
            "GET",
            "/api/operator/v2/services?limit=1&cursor=p-1",
            true,
        );
        assert_eq!(p["data"]["rows"][0]["serviceId"], "web");
        let (_, g) = http(api, "GET", "/api/operator/v2/graph", true);
        assert_eq!(g["data"]["rows"][1]["edges"][0]["fromServiceId"], "@db");
        assert_eq!(
            http(api, "GET", "/api/operator/v2/services/web/logs", true).0,
            404
        );
    });
    child.kill().unwrap();
    child.wait().unwrap();
    std::fs::remove_file(path).unwrap();
    checks.unwrap();
}
#[test]
fn thousand_independent_and_chain_ordering() {
    let independent = request(json!(
        (0..1000)
            .rev()
            .map(|i| json!({"id":format!("service-{i:04}"),"name":"Synthetic"}))
            .collect::<Vec<_>>()
    ));
    let expected: Vec<_> = (0..1000).map(|i| format!("service-{i:04}")).collect();
    assert_eq!(independent.global().unwrap(), expected);
    let chain = request(json!(
        (0..1000)
            .rev()
            .map(|i| {
                let mut s = json!({"id":format!("service-{i:04}"),"name":"Synthetic"});
                if i > 0 {
                    s["depend_on"] = json!([format!("service-{:04}", i - 1)]);
                }
                s
            })
            .collect::<Vec<_>>()
    ));
    assert_eq!(chain.global().unwrap(), expected);
}
#[test]
fn stable_equivalent_unicode_and_signed_zero_ordering() {
    let r = request(
        json!([{"id":"é","name":"Composed","serviceorder":0.0},{"id":"é","name":"Decomposed","serviceorder":-0.0},{"id":"consumer","name":"Consumer","depend_on":["é","é","é"]}]),
    );
    assert_eq!(r.dependencies("consumer").unwrap(), vec!["é", "é"]);
    assert_eq!(r.global().unwrap(), vec!["é", "é", "consumer"]);
}

// SPEC-2194 R1: actual owned child, authenticated identity, private parent EOF.
#[test]
fn supervised_identity_and_eof_lifetime() {
    use std::time::{Duration, Instant};
    for partial in [false, true] {
        let path = std::env::temp_dir().join(format!(
            "lasso-supervised-{}-{partial}.json",
            std::process::id()
        ));
        std::fs::write(&path, json!({"schemaVersion":"service-lasso-rust-snapshot.v1","services":[],"platform":"linux","arch":"x64"}).to_string()).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_lasso-engine-prototype"))
            .args(["supervised", path.to_str().unwrap(), "18446744073709551615"])
            .env("LASSO_PROTOTYPE_TOKEN", "fixture-only")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            tx.send(line).unwrap();
            let mut tail = String::new();
            reader.read_to_string(&mut tail).unwrap();
            tail
        });
        let checks = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let line = rx
                .recv_timeout(Duration::from_secs(5))
                .expect("bounded readiness");
            assert!(!line.contains("fixture-only"));
            let ready: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(ready.as_object().unwrap().len(), 4);
            assert_eq!(ready["generation"], u64::MAX);
            assert_eq!(ready["pid"], child.id());
            assert_eq!(ready["mode"], "supervised");
            let api = ready["api"].as_str().unwrap();
            assert!(api.starts_with("http://127.0.0.1:"));
            assert_ne!(api.rsplit(':').next().unwrap(), "0");
            assert_eq!(
                http(api, "GET", "/__lasso/health", false),
                (401, json!({"error":"authentication_required"}))
            );
            assert_eq!(http(api, "POST", "/__lasso/health", true).0, 405);
            assert_eq!(
                http(api, "GET", "/__lasso/health", true),
                (
                    200,
                    json!({"generation":u64::MAX,"pid":child.id(),"ready":true})
                )
            );
            assert_eq!(http(api, "GET", "/api/operator/v2/services", true).0, 200);
            let mut socket = if partial {
                Some(TcpStream::connect(api.strip_prefix("http://").unwrap()).unwrap())
            } else {
                None
            };
            if let Some(socket) = &mut socket {
                socket.write_all(b"GET /").unwrap();
                std::thread::sleep(Duration::from_millis(100));
            }
            let started = Instant::now();
            drop(child.stdin.take());
            loop {
                if let Some(status) = child.try_wait().unwrap() {
                    assert!(status.success());
                    break;
                }
                assert!(
                    started.elapsed() < Duration::from_secs(2),
                    "EOF failed to end actual process"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(
                TcpStream::connect(api.strip_prefix("http://").unwrap()).is_err(),
                "listener survived process exit"
            );
        }));
        if child.try_wait().unwrap().is_none() {
            child.kill().unwrap();
        }
        child.wait().unwrap();
        let tail = reader.join().unwrap();
        let mut stderr = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        std::fs::remove_file(path).unwrap();
        checks.unwrap();
        assert!(tail.is_empty());
        assert!(stderr.is_empty());
    }
}

#[test]
fn supervised_rejects_invalid_startup_without_readiness_or_secrets() {
    let path = std::env::temp_dir().join(format!(
        "lasso-invalid-supervised-{}.json",
        std::process::id()
    ));
    std::fs::write(&path, "{}").unwrap();
    let invalid_snapshot = Command::new(env!("CARGO_BIN_EXE_lasso-engine-prototype"))
        .args(["supervised", path.to_str().unwrap(), "1"])
        .env("LASSO_PROTOTYPE_TOKEN", "fixture-only")
        .output()
        .unwrap();
    assert!(!invalid_snapshot.status.success());
    assert!(invalid_snapshot.stdout.is_empty());
    std::fs::write(&path, json!({"schemaVersion":"service-lasso-rust-snapshot.v1","services":[],"platform":"linux","arch":"x64"}).to_string()).unwrap();
    for generation in ["0", "-1", "+1", "1.0", "18446744073709551616", ""] {
        let output = Command::new(env!("CARGO_BIN_EXE_lasso-engine-prototype"))
            .args(["supervised", path.to_str().unwrap(), generation])
            .env("LASSO_PROTOTYPE_TOKEN", "fixture-secret-must-not-appear")
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(
            !String::from_utf8_lossy(&output.stderr).contains("fixture-secret-must-not-appear")
        );
    }
    std::fs::write(&path, json!({"schemaVersion":"service-lasso-rust-snapshot.v1","services":[],"platform":"linux","arch":"x64"}).to_string()).unwrap();
    for token in [None, Some(""), Some("invalid token")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lasso-engine-prototype"));
        command
            .args(["supervised", path.to_str().unwrap(), "1"])
            .env_remove("LASSO_PROTOTYPE_TOKEN");
        if let Some(token) = token {
            command.env("LASSO_PROTOTYPE_TOKEN", token);
        }
        let output = command.output().unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("invalid token"));
    }
    std::fs::remove_file(path).unwrap();
}
