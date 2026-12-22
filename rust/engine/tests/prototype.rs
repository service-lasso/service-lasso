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
