//! Real owned source, accepted failed operation, CAS, lease and crash recovery.
use lasso_native::runtime::{
    Runtime,
    inbox::{self, Transition},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
fn tool(name: &str) -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_lasso-native")).with_file_name(format!(
        "lasso-process-{name}{}",
        std::env::consts::EXE_SUFFIX
    ))
}
struct Stack {
    _dir: tempfile::TempDir,
    root: PathBuf,
    catalog: PathBuf,
    _held: TcpListener,
}
impl Stack {
    fn new(initialize: bool) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("lasso-inbox-test-")
            .tempdir()
            .unwrap();
        fs::write(
            dir.path().join("INBOX-FIXTURE"),
            b"generated-inbox-only-v1\n",
        )
        .unwrap();
        let root = dir.path().join("workspace");
        let mut ws = lasso_state::create_private_workspace(&root).unwrap();
        if initialize {
            let source = inbox::fresh_inbox_document(&ws).unwrap();
            ws.commit(0, vec![lasso_state::Change::put(inbox::KEY, source)])
                .unwrap();
        }
        drop(ws);
        let held = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        let catalog = dir.path().join("services");
        fs::create_dir_all(catalog.join("blocked")).unwrap();
        fs::write(catalog.join("blocked/service.json"),json!({"id":"blocked","name":"Blocked","executable":tool("fixture"),"args":["leaf","127.0.0.1:${SERVICE_PORT}"],"ports":{"service":port},"healthchecks":[{"type":"tcp","port":"${SERVICE_PORT}"}]}).to_string()).unwrap();
        Self {
            _dir: dir,
            root,
            catalog,
            _held: held,
        }
    }
    fn open(&self) -> Runtime {
        Runtime::open(&self.root, &self.catalog, &tool("custodian")).unwrap()
    }
    fn value(&self) -> Value {
        serde_json::from_slice(
            &fs::read(self.root.join(".service-lasso/native-state/state.json")).unwrap(),
        )
        .unwrap()
    }
    fn event(&self) -> String {
        self.value()["documents"][inbox::KEY]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|v| v.as_object().unwrap().keys().next().cloned())
            .unwrap()
    }
    fn fail(&self, rt: &mut Runtime) {
        let request = serde_json::from_value(
            json!({"action":"start","serviceId":"blocked","generation":rt.revision()}),
        )
        .unwrap();
        assert!(rt.execute_once(request, &"a".repeat(64)).is_err());
        assert_eq!(rt.inbox_counts().unwrap()["inbox"]["counts"]["total"], 1);
    }
}
#[test]
fn missing_corrupt_and_foreign_sources_never_publish_empty_success() {
    let missing = Stack::new(false);
    let rt = missing.open();
    assert!(rt.inbox_counts().is_err());
    drop(rt);
    let ws = lasso_state::Workspace::open(&missing.root).unwrap();
    assert!(inbox::fresh_inbox_document(&ws).is_err());
    drop(ws);
    let corrupt = Stack::new(false);
    let mut ws = lasso_state::Workspace::open(&corrupt.root).unwrap();
    ws.commit(
        0,
        vec![lasso_state::Change::put(
            inbox::KEY,
            json!({"schemaVersion":"foreign","items":[]}),
        )],
    )
    .unwrap();
    drop(ws);
    let rt = corrupt.open();
    assert!(rt.inbox_counts().is_err());
    drop(rt);
    assert_eq!(
        corrupt.value()["documents"][inbox::KEY]["schemaVersion"],
        "foreign"
    );
    let foreign = Stack::new(false);
    fs::create_dir(foreign.root.join(".state")).unwrap();
    fs::write(
        foreign.root.join(".state/operator-inbox.json"),
        b"{\"items\":[]}",
    )
    .unwrap();
    assert!(Runtime::open(&foreign.root, &foreign.catalog, &tool("custodian")).is_err());
}
#[test]
fn old_reader_lifecycle_without_epoch_never_yields_stale_counts() {
    let s = Stack::new(true);
    drop(s.open());
    let mut ws = lasso_state::Workspace::open(&s.root).unwrap();
    let mut lifecycle = ws.read("lifecycle-v1").unwrap().unwrap();
    lifecycle.as_object_mut().unwrap().remove("inbox_epoch");
    let original = ws.read(inbox::KEY).unwrap();
    ws.commit(
        ws.generation().unwrap(),
        vec![lasso_state::Change::put("lifecycle-v1", lifecycle)],
    )
    .unwrap();
    drop(ws);
    let rt = s.open();
    assert!(rt.inbox_counts().is_err());
    drop(rt);
    assert_eq!(
        lasso_state::Workspace::open(&s.root)
            .unwrap()
            .read(inbox::KEY)
            .unwrap(),
        original
    );
}
#[test]
#[ignore = "requires exact pre-Inbox native binary"]
fn actual_pre_inbox_core_is_fenced_in_both_directions() {
    let previous = std::env::var_os("LASSO_PRE_INBOX_NATIVE").expect("explicit previous binary");
    let old_first = Stack::new(true);
    let run = |s: &Stack| {
        let mut child = Command::new(&previous)
            .arg("supervise")
            .arg(&s.root)
            .arg(&s.catalog)
            .arg(tool("custodian"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= end {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("old native did not terminate");
            }
            thread::sleep(Duration::from_millis(10));
        }
    };
    assert!(run(&old_first).success());
    if let Ok(rt) = Runtime::open(&old_first.root, &old_first.catalog, &tool("custodian")) {
        assert!(rt.inbox_counts().is_err());
    }
    let new_first = Stack::new(true);
    drop(new_first.open());
    let before = new_first.value();
    assert!(!run(&new_first).success());
    assert_eq!(new_first.value(), before);
    assert_eq!(
        new_first.open().inbox_counts().unwrap()["inbox"]["counts"]["total"],
        0
    );
}
#[test]
fn actual_operation_dedupes_and_transitions_are_fenced_and_durable() {
    let s = Stack::new(true);
    let mut rt = s.open();
    assert_eq!(rt.inbox_counts().unwrap()["inbox"]["counts"]["total"], 0);
    assert!(matches!(
        lasso_state::Workspace::open(&s.root),
        Err(lasso_state::Error::Busy)
    ));
    s.fail(&mut rt);
    let id = s.event();
    assert_ne!(id, "a".repeat(64));
    let revision = rt.revision();
    rt.transition_inbox(revision, &id, Transition::Read)
        .unwrap();
    assert!(
        rt.transition_inbox(revision, &id, Transition::Hide)
            .is_err()
    );
    rt.transition_inbox(rt.revision(), &id, Transition::Hide)
        .unwrap();
    let counts = rt.inbox_counts().unwrap();
    assert_eq!(counts["inbox"]["counts"]["hidden"], 1);
    assert_eq!(counts["inbox"]["counts"]["read"], 1);
    assert_eq!(counts["inbox"]["counts"]["byFilter"]["errors"], 0);
    rt.shutdown().unwrap();
    drop(rt);
    let mut rt = s.open();
    assert_eq!(rt.inbox_counts().unwrap(), counts);
    let request = serde_json::from_value(
        json!({"action":"start","serviceId":"blocked","generation":rt.revision()}),
    )
    .unwrap();
    assert!(rt.execute_once(request, &"a".repeat(64)).is_err());
    assert_eq!(rt.inbox_counts().unwrap(), counts);
    rt.shutdown().unwrap();
}
fn kill_and_wait(child: &mut Child) {
    let _ = child.kill();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if child.try_wait().unwrap().is_some() {
            return;
        }
        assert!(Instant::now() < deadline, "fixture teardown unconfirmed");
        thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn interrupted_joint_inbox_and_lifecycle_publication_recovers_together() {
    let worker = Path::new(env!("CARGO_BIN_EXE_lasso-native"))
        .parent()
        .unwrap()
        .join("examples")
        .join(format!(
            "inbox-journal-worker{}",
            std::env::consts::EXE_SUFFIX
        ));
    assert!(worker.is_file(), "build inbox-journal-worker example first");
    for phase in ["JournalSynced", "Published"] {
        let s = Stack::new(true);
        let mut rt = s.open();
        s.fail(&mut rt);
        rt.shutdown().unwrap();
        drop(rt);
        let mut child = Command::new(&worker)
            .args([s.root.to_str().unwrap(), phase])
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut line = String::new();
            let result = BufReader::new(stdout).read_line(&mut line).map(|_| line);
            let _ = tx.send(result);
        });
        let line = rx.recv_timeout(Duration::from_secs(10));
        kill_and_wait(&mut child);
        assert_eq!(line.unwrap().unwrap(), "PAUSED\n");
        let ws = lasso_state::Workspace::open(&s.root).unwrap();
        let snapshot = ws.snapshot().unwrap();
        let is_new = phase == "Published";
        assert_eq!(
            snapshot.documents["lifecycle-v1"]["phase"] == "inbox_transition",
            is_new
        );
        drop(ws);
        let rt = s.open();
        assert_eq!(
            rt.inbox_counts().unwrap()["inbox"]["counts"]["read"],
            if is_new { 1 } else { 0 }
        );
    }
}
