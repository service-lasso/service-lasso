use lasso_native::runtime::{Request, Runtime};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
fn tool(name: &str) -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_lasso-native")).with_file_name(format!(
        "lasso-process-{name}{}",
        std::env::consts::EXE_SUFFIX
    ))
}
fn open(base: &Path) -> Runtime {
    Runtime::open(
        &base.join("workspace"),
        &base.join("services"),
        &tool("custodian"),
    )
    .unwrap()
}
fn action(rt: &mut Runtime, id: &str, action: &str) -> Value {
    rt.dispatch(Request {
        service_id: Some(id.into()),
        action: action.into(),
        generation: Some(rt.revision()),
        offline: true,
    })
    .unwrap()
}
fn prepare(base: &Path, port: u16) {
    drop(lasso_state::create_private_workspace(base.join("workspace")).unwrap());
    for id in [
        "@archive",
        "@java",
        "@localcert",
        "@nginx",
        "@traefik",
        "@node",
        "@python",
        "@secretsbroker",
        "echo-service",
        "@serviceadmin",
        "@tui",
        "@cli",
        "outside",
    ] {
        let dir = base.join("services").join(id);
        fs::create_dir_all(&dir).unwrap();
        let mut m = json!({"id":id,"name":id,"enabled":false});
        if ["@nginx", "echo-service", "outside"].contains(&id) {
            m["enabled"] = json!(true);
            m["executable"] = json!(tool("fixture"));
            m["args"] = json!(["sleep"]);
        }
        if id == "echo-service" {
            m["depend_on"] = json!(["@nginx"]);
            m["ports"] = json!({"service":port});
            m["args"] = json!(["tree", "127.0.0.1:${SERVICE_PORT}"]);
            m["healthchecks"] = json!([{"type":"tcp","port":"${SERVICE_PORT}"}]);
        }
        fs::write(dir.join("service.json"), m.to_string()).unwrap();
    }
    let mut rt = open(base);
    assert!(rt.start_prepared_checkout(rt.revision(), false).is_err());
    for id in ["@nginx", "echo-service"] {
        action(&mut rt, id, "configure");
    }
    rt.shutdown().unwrap();
}
#[test]
fn late_failure_keeps_prior_owner_and_only_commits_a_complete_stack() {
    let tmp = tempfile::tempdir().unwrap();
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    prepare(tmp.path(), occupied.local_addr().unwrap().port());
    let mut rt = open(tmp.path());
    action(&mut rt, "outside", "start");
    let pid = action(&mut rt, "outside", "status")["pid"].clone();
    assert!(pid.is_number());
    let generation = rt.revision();
    assert!(rt.start_prepared_checkout(generation - 1, false).is_err());
    assert!(
        rt.start_prepared_checkout(generation, true)
            .unwrap()
            .is_empty()
    );
    assert_eq!(generation, rt.revision());
    assert!(rt.start_prepared_checkout(generation, false).is_err());
    assert!(rt.revision() > generation);
    assert!(!rt.running("@nginx") && !rt.running("echo-service"));
    assert_eq!(action(&mut rt, "outside", "status")["pid"], pid);
    drop(occupied);
    assert_eq!(
        rt.start_prepared_checkout(rt.revision(), false).unwrap(),
        ["@nginx", "echo-service"]
    );
    assert!(!rt.autostart_enabled().unwrap());
    assert!(
        rt.start_prepared_checkout(rt.revision(), false)
            .unwrap()
            .is_empty()
    );
    assert_eq!(action(&mut rt, "outside", "status")["pid"], pid);
    drop(rt);
    let mut rt = open(tmp.path());
    for id in ["@nginx", "echo-service", "outside"] {
        assert!(rt.running(id));
    }
    rt.shutdown().unwrap();
}
#[test]
fn lost_configuration_is_not_materialized() {
    let tmp = tempfile::tempdir().unwrap();
    prepare(
        tmp.path(),
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port(),
    );
    let mut rt = open(tmp.path());
    let dir = tmp
        .path()
        .join("workspace/.service-lasso/native-state/services/run/echo-service");
    fs::rename(&dir, tmp.path().join("moved")).unwrap();
    let before = rt.revision();
    assert!(rt.start_prepared_checkout(before, false).is_err());
    assert!(!dir.exists() && !rt.running("@nginx"));
    assert_eq!(rt.revision(), before);
}
#[test]
fn interrupted_checkout_child() {
    let Some(base) = std::env::var_os("LASSO_TEST_CHECKOUT_2517") else {
        return;
    };
    let mut rt = open(Path::new(&base));
    action(&mut rt, "outside", "start");
    rt.observe(|phase| {
        if phase == std::env::var("LASSO_CUT_2517").unwrap() {
            println!("READY-2517");
            loop {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    });
    rt.start_prepared_checkout(rt.revision(), false).unwrap();
    panic!("missing interruption");
}
#[test]
fn physical_kill_does_not_adopt_partial_desired_roots() {
    for cut in ["checkout_owner_ready", "checkout_commit_ready"] {
        let tmp = tempfile::tempdir().unwrap();
        let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
        prepare(tmp.path(), occupied.local_addr().unwrap().port());
        drop(occupied);
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "interrupted_checkout_child", "--nocapture"])
            .env("LASSO_TEST_CHECKOUT_2517", tmp.path())
            .env("LASSO_CUT_2517", cut)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let pipe = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for s in BufReader::new(pipe).lines().map_while(Result::ok) {
                if s.contains("READY-2517") {
                    let _ = tx.send(());
                    break;
                }
            }
        });
        let reached = rx.recv_timeout(Duration::from_secs(20));
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());
        reached.unwrap();
        let mut rt = open(tmp.path());
        assert!(!rt.running("@nginx") && !rt.running("echo-service") && rt.running("outside"));
        assert_eq!(
            rt.start_prepared_checkout(rt.revision(), false).unwrap(),
            ["@nginx", "echo-service"]
        );
        rt.shutdown().unwrap();
    }
}
