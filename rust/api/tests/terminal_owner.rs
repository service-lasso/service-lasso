#![cfg(target_os = "linux")]
//! Actual native PTY owner proof; HTTP and consuming clients remain separate.
use axum::http::HeaderMap;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use lasso_api::terminal_http::{
    self,
    owner::{Authority, Owner, Refusal},
};
use lasso_native::runtime::Runtime;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};
fn lifecycle(rt: &mut Runtime, action: &str) {
    rt.dispatch(
        serde_json::from_value(
            json!({"action":action,"serviceId":"echo-tui","generation":rt.revision()}),
        )
        .unwrap(),
    )
    .unwrap();
}
struct FixtureRoot(Option<tempfile::TempDir>);
impl FixtureRoot {
    fn path(&self) -> &Path {
        self.0.as_ref().unwrap().path()
    }
}
impl Drop for FixtureRoot {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let retained = self.0.take().unwrap().keep();
            eprintln!("retained-terminal-owner-fixture {}", retained.display());
        }
    }
}
fn fixture() -> (FixtureRoot, Runtime) {
    fixture_options(true)
}
fn fixture_options(terminal: bool) -> (FixtureRoot, Runtime) {
    let root = FixtureRoot(Some(tempfile::tempdir().unwrap()));
    let workspace = root.path().join("workspace");
    fs::create_dir(&workspace).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&workspace, fs::Permissions::from_mode(0o700)).unwrap();
    let catalog = root.path().join("services");
    let service = catalog.join("echo-tui");
    fs::create_dir_all(&service).unwrap();
    let tools = Path::new(env!("CARGO_BIN_EXE_lasso-gateway"))
        .parent()
        .unwrap();
    let mut declaration = json!({"id":"echo-tui","name":"Echo",
        "executable":tools.join("lasso-process-fixture"),"args":["pty"],
        "env":{"PTY_TAIL_READY":root.path().join("tail-ready")},
        "terminal":{"enabled":true,"rows":30,"cols":100}});
    if !terminal {
        declaration.as_object_mut().unwrap().remove("terminal");
    }
    fs::write(
        service.join("service.json"),
        serde_json::to_vec(&declaration).unwrap(),
    )
    .unwrap();
    let rt = Runtime::open(&workspace, &catalog, &tools.join("lasso-process-custodian")).unwrap();
    (root, rt)
}
#[allow(clippy::too_many_arguments)]
fn call(
    owner: &mut Owner,
    rt: &mut Runtime,
    actor: [u8; 32],
    method: &str,
    suffix: &str,
    body: Value,
    viewer: Option<&str>,
    controller: Option<&str>,
    active: &dyn Fn(&[u8; 32]) -> bool,
) -> Result<Value, Refusal> {
    let target = format!("/api/operator/v2/services/echo-tui/terminal{suffix}");
    let selection = terminal_http::select(method, &target).unwrap_or_else(|_| panic!("test route"));
    let mut headers = HeaderMap::new();
    headers.insert("host", "127.0.0.1:1".parse().unwrap());
    headers.insert("content-type", "application/json".parse().unwrap());
    if let Some(token) = viewer {
        headers.insert("x-service-lasso-terminal-viewer", token.parse().unwrap());
    }
    if let Some(token) = controller {
        headers.insert(
            "x-service-lasso-terminal-controller",
            token.parse().unwrap(),
        );
    }
    let keys = terminal_http::transport(
        method,
        &target,
        &headers,
        if method == "GET" {
            0
        } else {
            serde_json::to_vec(&body).unwrap().len()
        },
    )
    .unwrap_or_else(|_| panic!("test transport"));
    let body = terminal_http::body(selection.kind, &body).unwrap_or_else(|_| panic!("test body"));
    owner.dispatch(
        rt,
        selection,
        body,
        keys,
        Authority {
            actor,
            current: &|| active(&actor),
            active_actor: active,
        },
    )
}
fn admitted(result: Result<Value, Refusal>) -> Value {
    match result {
        Ok(v) => v,
        Err(e) => panic!("refused {} {}", e.status, e.code),
    }
}
fn denied(result: Result<Value, Refusal>, status: u16) {
    match result {
        Ok(_) => panic!("unexpected admission"),
        Err(e) => assert_eq!(e.status, status),
    }
}
fn text(page: &Value) -> Vec<u8> {
    page["frames"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|frame| {
            frame["dataBase64Parts"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|part| STANDARD.decode(part.as_str().unwrap()).unwrap())
        })
        .collect()
}
#[test]
fn actual_native_viewers_confirmation_exclusivity_logout_and_final_tail() {
    let (root, mut rt) = fixture();
    let mut owner = match Owner::new(&rt, "native-owner-fixture".into()) {
        Ok(v) => v,
        Err(_) => panic!("owner root"),
    };
    let logged_in = Cell::new(true);
    let a = [1; 32];
    let b = [2; 32];
    let active = |actor: &[u8; 32]| *actor != a || logged_in.get();
    let blocked = admitted(call(
        &mut owner,
        &mut rt,
        a,
        "GET",
        "",
        Value::Null,
        None,
        None,
        &active,
    ));
    assert_eq!(blocked["availability"]["available"], false);
    assert_eq!(blocked["availability"]["supported"], true);
    lifecycle(&mut rt, "start");
    let first = admitted(call(
        &mut owner,
        &mut rt,
        a,
        "POST",
        "/attach",
        json!({}),
        None,
        None,
        &active,
    ));
    let first_token = first["leaseToken"].as_str().unwrap().to_owned();
    let original_session = first["sessionId"].clone();
    let second = admitted(call(
        &mut owner,
        &mut rt,
        b,
        "POST",
        "/attach",
        json!({}),
        None,
        None,
        &active,
    ));
    let second_token = second["leaseToken"].as_str().unwrap().to_owned();
    assert_ne!(first_token, second_token);
    assert_eq!(original_session, second["sessionId"]);
    denied(
        call(
            &mut owner,
            &mut rt,
            b,
            "GET",
            "/output",
            Value::Null,
            Some(&first_token),
            None,
            &active,
        ),
        403,
    );
    let plan = admitted(call(
        &mut owner,
        &mut rt,
        a,
        "POST",
        "/input/preview",
        json!({}),
        Some(&first_token),
        None,
        &active,
    ));
    let confirmation = json!({"planId":plan["planId"],"confirmationId":plan["confirmation"]["id"],"confirmationResponse":plan["confirmation"]["phraseKey"]});
    let enabled = admitted(call(
        &mut owner,
        &mut rt,
        a,
        "POST",
        "/input/enable",
        confirmation.clone(),
        Some(&first_token),
        None,
        &active,
    ));
    assert_ne!(enabled["controllerToken"], first["leaseToken"]);
    denied(
        call(
            &mut owner,
            &mut rt,
            a,
            "POST",
            "/input/enable",
            confirmation,
            Some(&first_token),
            None,
            &active,
        ),
        409,
    );
    denied(
        call(
            &mut owner,
            &mut rt,
            b,
            "POST",
            "/input/preview",
            json!({}),
            Some(&second_token),
            None,
            &active,
        ),
        422,
    );
    logged_in.set(false);
    denied(
        call(
            &mut owner,
            &mut rt,
            a,
            "GET",
            "/output",
            Value::Null,
            Some(&first_token),
            None,
            &active,
        ),
        401,
    );
    let plan = admitted(call(
        &mut owner,
        &mut rt,
        b,
        "POST",
        "/input/preview",
        json!({}),
        Some(&second_token),
        None,
        &active,
    ));
    let enabled = admitted(call(
        &mut owner,
        &mut rt,
        b,
        "POST",
        "/input/enable",
        json!({"planId":plan["planId"],"confirmationId":plan["confirmation"]["id"],"confirmationResponse":plan["confirmation"]["phraseKey"]}),
        Some(&second_token),
        None,
        &active,
    ));
    let control = enabled["controllerToken"].as_str().unwrap().to_owned();
    admitted(call(
        &mut owner,
        &mut rt,
        b,
        "POST",
        "/resize",
        json!({"rows":36,"cols":120}),
        Some(&second_token),
        Some(&control),
        &active,
    ));
    let input = b"one-native-input\n";
    let accepted = admitted(call(
        &mut owner,
        &mut rt,
        b,
        "POST",
        "/input",
        json!({"dataBase64":STANDARD.encode(input)}),
        Some(&second_token),
        Some(&control),
        &active,
    ));
    assert_eq!(accepted["byteLength"], input.len());
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        let page = admitted(call(
            &mut owner,
            &mut rt,
            b,
            "GET",
            "/output",
            Value::Null,
            Some(&second_token),
            None,
            &active,
        ));
        let bytes = text(&page);
        let value = String::from_utf8_lossy(&bytes);
        if value.contains("accepted=one-native-input") && value.contains("size=36x120") {
            assert_eq!(value.matches("accepted=one-native-input").count(), 1);
            break;
        }
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(5));
    }
    admitted(call(
        &mut owner,
        &mut rt,
        b,
        "POST",
        "/input",
        json!({"dataBase64":STANDARD.encode(b"tail\n")}),
        Some(&second_token),
        Some(&control),
        &active,
    ));
    while !root.path().join("tail-ready").exists() {
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(5));
    }
    lifecycle(&mut rt, "stop");
    let closed = admitted(call(
        &mut owner,
        &mut rt,
        b,
        "GET",
        "/output",
        Value::Null,
        Some(&second_token),
        None,
        &active,
    ));
    assert_eq!(closed["closed"], true);
    assert!(String::from_utf8_lossy(&text(&closed)).contains("private-final-tail-witness"));
    denied(
        call(
            &mut owner,
            &mut rt,
            b,
            "POST",
            "/input",
            json!({"dataBase64":"eA=="}),
            Some(&second_token),
            Some(&control),
            &active,
        ),
        403,
    );
    lifecycle(&mut rt, "start");
    denied(
        call(
            &mut owner,
            &mut rt,
            b,
            "GET",
            "/output",
            Value::Null,
            Some(&second_token),
            None,
            &active,
        ),
        409,
    );
    let fresh = admitted(call(
        &mut owner,
        &mut rt,
        b,
        "GET",
        "",
        Value::Null,
        None,
        None,
        &active,
    ));
    assert_ne!(fresh["sessionId"], original_session);
    assert!(
        !serde_json::to_string(rt.audit())
            .unwrap()
            .contains("one-native-input")
    );
    rt.shutdown().unwrap();
}
fn enable(
    owner: &mut Owner,
    rt: &mut Runtime,
    actor: [u8; 32],
    viewer: &str,
    active: &dyn Fn(&[u8; 32]) -> bool,
) -> Value {
    let plan = admitted(call(
        owner,
        rt,
        actor,
        "POST",
        "/input/preview",
        json!({}),
        Some(viewer),
        None,
        active,
    ));
    admitted(call(
        owner,
        rt,
        actor,
        "POST",
        "/input/enable",
        json!({"planId":plan["planId"],"confirmationId":plan["confirmation"]["id"],"confirmationResponse":plan["confirmation"]["phraseKey"]}),
        Some(viewer),
        None,
        active,
    ))
}
#[test]
fn failed_delivery_and_source_replacement_never_transfer_a_grant() {
    let (root, mut rt) = fixture();
    lifecycle(&mut rt, "start");
    let mut owner = match Owner::new(&rt, "native-owner-fixture".into()) {
        Ok(v) => v,
        Err(_) => panic!("owner root"),
    };
    let actor = [3; 32];
    let active = |_: &[u8; 32]| true;
    let failed = admitted(call(
        &mut owner,
        &mut rt,
        actor,
        "POST",
        "/attach",
        json!({}),
        None,
        None,
        &active,
    ));
    let failed_token = failed["leaseToken"].as_str().unwrap();
    owner.delivery_failed(&failed);
    denied(
        call(
            &mut owner,
            &mut rt,
            actor,
            "GET",
            "/output",
            Value::Null,
            Some(failed_token),
            None,
            &active,
        ),
        403,
    );
    let attached = admitted(call(
        &mut owner,
        &mut rt,
        actor,
        "POST",
        "/attach",
        json!({}),
        None,
        None,
        &active,
    ));
    let viewer = attached["leaseToken"].as_str().unwrap();
    let control = enable(&mut owner, &mut rt, actor, viewer, &active);
    owner.delivery_failed(&control);
    denied(
        call(
            &mut owner,
            &mut rt,
            actor,
            "POST",
            "/input",
            json!({"dataBase64":"eA=="}),
            Some(viewer),
            control["controllerToken"].as_str(),
            &active,
        ),
        403,
    );
    let enabled = enable(&mut owner, &mut rt, actor, viewer, &active);
    let source = root.path().join("services/echo-tui");
    let held = root.path().join("held-source");
    fs::rename(&source, &held).unwrap();
    fs::create_dir(&source).unwrap();
    fs::copy(held.join("service.json"), source.join("service.json")).unwrap();
    denied(
        call(
            &mut owner,
            &mut rt,
            actor,
            "POST",
            "/input",
            json!({"dataBase64":"eA=="}),
            Some(viewer),
            enabled["controllerToken"].as_str(),
            &active,
        ),
        409,
    );
    fs::remove_dir_all(&source).unwrap();
    fs::rename(&held, &source).unwrap();
    denied(
        call(
            &mut owner,
            &mut rt,
            actor,
            "GET",
            "",
            Value::Null,
            None,
            None,
            &active,
        ),
        409,
    );
    assert!(rt.running("echo-tui"));
    lifecycle(&mut rt, "restart");
    let fresh = admitted(call(
        &mut owner,
        &mut rt,
        actor,
        "GET",
        "",
        Value::Null,
        None,
        None,
        &active,
    ));
    assert_ne!(fresh["sessionId"], attached["sessionId"]);
    rt.shutdown().unwrap();
}
#[test]
fn real_incomplete_input_quarantines_control_without_resend_or_restart() {
    let (_root, mut rt) = fixture();
    lifecycle(&mut rt, "start");
    let mut owner = match Owner::new(&rt, "native-owner-fixture".into()) {
        Ok(v) => v,
        Err(_) => panic!("owner root"),
    };
    let actor = [4; 32];
    let active = |_: &[u8; 32]| true;
    let attached = admitted(call(
        &mut owner,
        &mut rt,
        actor,
        "POST",
        "/attach",
        json!({}),
        None,
        None,
        &active,
    ));
    let viewer = attached["leaseToken"].as_str().unwrap();
    let control = enable(&mut owner, &mut rt, actor, viewer, &active);
    let controller = control["controllerToken"].as_str();
    admitted(call(
        &mut owner,
        &mut rt,
        actor,
        "POST",
        "/input",
        json!({"dataBase64":STANDARD.encode(b"pause\n")}),
        Some(viewer),
        controller,
        &active,
    ));
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        let output = admitted(call(
            &mut owner,
            &mut rt,
            actor,
            "GET",
            "/output",
            Value::Null,
            Some(viewer),
            None,
            &active,
        ));
        if String::from_utf8_lossy(&text(&output)).contains("paused") {
            break;
        }
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(5));
    }
    let input = json!({"dataBase64":STANDARD.encode(vec![b'p';48000])});
    denied(
        call(
            &mut owner,
            &mut rt,
            actor,
            "POST",
            "/input",
            input.clone(),
            Some(viewer),
            controller,
            &active,
        ),
        422,
    );
    denied(
        call(
            &mut owner,
            &mut rt,
            actor,
            "POST",
            "/input",
            input,
            Some(viewer),
            controller,
            &active,
        ),
        403,
    );
    denied(
        call(
            &mut owner,
            &mut rt,
            actor,
            "POST",
            "/input/preview",
            json!({}),
            Some(viewer),
            None,
            &active,
        ),
        403,
    );
    let metadata = admitted(call(
        &mut owner,
        &mut rt,
        actor,
        "GET",
        "",
        Value::Null,
        None,
        None,
        &active,
    ));
    assert_eq!(metadata["availability"]["available"], true);
    assert_eq!(metadata["inputAllowed"], false);
    assert_eq!(
        serde_json::to_string(rt.audit())
            .unwrap()
            .matches("\"byteLength\":48000")
            .count(),
        1
    );
    assert!(rt.running("echo-tui"));
    lifecycle(&mut rt, "restart");
    let metadata = admitted(call(
        &mut owner,
        &mut rt,
        actor,
        "GET",
        "",
        Value::Null,
        None,
        None,
        &active,
    ));
    assert_eq!(metadata["inputAllowed"], true);
    assert_ne!(metadata["sessionId"], attached["sessionId"]);
    rt.shutdown().unwrap();
}

#[test]
fn undeclared_terminal_control_refuses_permission_and_viewers_refuse_capability() {
    let (_root, mut rt) = fixture_options(false);
    let mut owner = match Owner::new(&rt, "native-owner-fixture".into()) {
        Ok(v) => v,
        Err(_) => panic!("owner root"),
    };
    let actor = [5; 32];
    let active = |_: &[u8; 32]| true;
    let metadata = admitted(call(
        &mut owner,
        &mut rt,
        actor,
        "GET",
        "",
        Value::Null,
        None,
        None,
        &active,
    ));
    assert_eq!(metadata["availability"]["supported"], false);
    assert_eq!(metadata["sessionId"], Value::Null);
    for suffix in ["/attach", "/input/disable", "/detach"] {
        denied(
            call(
                &mut owner,
                &mut rt,
                actor,
                "POST",
                suffix,
                json!({}),
                None,
                None,
                &active,
            ),
            422,
        );
    }
    denied(
        call(
            &mut owner,
            &mut rt,
            actor,
            "GET",
            "/output",
            Value::Null,
            None,
            None,
            &active,
        ),
        422,
    );
    for (suffix, body) in [
        ("/input/preview", json!({})),
        (
            "/input/enable",
            json!({"planId":"p","confirmationId":"c","confirmationResponse":"r"}),
        ),
        ("/input", json!({"dataBase64":"eA=="})),
        ("/resize", json!({"rows":24,"cols":80})),
    ] {
        denied(
            call(
                &mut owner, &mut rt, actor, "POST", suffix, body, None, None, &active,
            ),
            403,
        );
    }
    assert!(!rt.running("echo-tui"));
    rt.shutdown().unwrap();
}
