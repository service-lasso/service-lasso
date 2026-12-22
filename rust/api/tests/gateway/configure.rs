use super::*;

#[test]
fn confirmed_configuration_survives_reopen_and_preserves_drift() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("workspace");
    drop(lasso_state::create_private_workspace(&work).unwrap());
    let svc = dir.path().join("services/demo");
    fs::create_dir_all(&svc).unwrap();
    fs::write(svc.join("service.json"),json!({"id":"demo","name":"Demo","executable":tool("fixture"),"args":["sleep"],"config":{"files":[{"path":"runtime/demo.txt","content":"do-not-project-this"}]}}).to_string()).unwrap();
    let (mut owner, host) = launch(dir);
    let route = "/api/services/demo/config";
    let confirm = r#"{"confirm":true}"#;
    let base = "/api/operator/v2/services/demo";
    let preview = format!("{base}/preview");
    let execute = format!("{base}/execute");
    let availability = format!("{base}/lifecycle-availability");
    send(&host, route, OBSERVER, "", confirm, 403);
    send(&host, route, ADMIN, "", "{}", 400);
    send(
        &host,
        "/api/services/demo/configure",
        ADMIN,
        "",
        confirm,
        400,
    );
    let grant = &send(&host, &availability, ADMIN, "", "", 200)["data"];
    let rev = &grant["definitionRevision"];
    let request=json!({"actionId":"service_configure","definitionRevision":rev,"expectedRevision":rev,"input":{}}).to_string();
    send(&host, &preview, OBSERVER, "", &request, 403);
    let plan = || {
        let p = &send(&host, &preview, ADMIN, "", &request, 200)["data"];
        assert_eq!(p["effects"], json!(["materialize_config"]));
        assert_eq!(p["targets"], json!(["demo"]));
        json!({"planId":p["planId"],"confirmationId":p["confirmation"]["id"],"confirmationResponse":p["confirmation"]["phraseKey"],"expectedRevision":rev,"idempotencyKey":"config-proof"}).to_string()
    };
    let stale = plan();
    let root = work.join(".service-lasso/native-state/services/run/demo");
    assert!(!root.exists());
    let header = "Idempotency-Key: config-direct\r\n";
    let first = send(&host, route, ADMIN, header, confirm, 200);
    assert_eq!(first["state"]["configured"], true);
    assert_eq!(first["state"]["running"], false);
    assert_eq!(first, send(&host, route, ADMIN, header, confirm, 200));
    send(&host, &execute, ADMIN, "", &stale, 409);
    let path = root.join(rev.as_str().unwrap()).join("runtime/demo.txt");
    assert_eq!(fs::read_to_string(&path).unwrap(), "do-not-project-this");
    let valid = plan();
    send(&host, &execute, OBSERVER, "", &valid, 403);
    let op = send(&host, &execute, ADMIN, "", &valid, 200);
    assert_eq!(op["data"]["operation"]["status"], "succeeded");
    assert!(owner.close());
    let (mut restored, host) = launch(owner.root.take().unwrap());
    let replay = send(&host, &execute, ADMIN, "", &valid, 200);
    assert_eq!(op["data"]["operation"], replay["data"]["operation"]);
    send(&host, "/api/services/demo/start", ADMIN, "", confirm, 200);
    let blocked = &send(&host, &availability, ADMIN, "", "", 200)["data"]["mutationBindings"];
    let binding = blocked
        .as_array()
        .unwrap()
        .iter()
        .find(|binding| binding["actionId"] == "service_configure")
        .unwrap();
    assert_eq!(binding["availability"]["available"], false);
    assert!(binding["expectedRevision"].is_null());
    send(&host, &preview, ADMIN, "", &request, 409);
    send(&host, route, ADMIN, "", confirm, 409);
    send(&host, "/api/services/demo/stop", ADMIN, "", confirm, 200);
    fs::write(&path, "operator edit").unwrap();
    send(&host, route, ADMIN, "", confirm, 409);
    assert_eq!(fs::read_to_string(&path).unwrap(), "operator edit");
    assert_eq!(
        send(&host, "/api/services", OBSERVER, "", "", 200)["services"][0]["lifecycle"]["configured"],
        false
    );
    assert!(restored.close());
}
