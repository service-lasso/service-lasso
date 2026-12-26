#[allow(dead_code)]
#[path = "../src/operator_network.rs"]
mod operator_network;
#[allow(dead_code)]
#[path = "../src/operator_routes.rs"]
mod operator_routes;
use serde_json::json;
use std::collections::BTreeMap;
#[test]
fn unrelated_or_stopped_ports_never_become_an_allocation() {
    let manifest = json!({"ports":{"first":8123,"second":8234},"endpoints":[{"id":"link","kind":"url","target":"first"}]});
    let selected = BTreeMap::from([("unrelated".into(), 8123), ("second".into(), 8234)]);
    let rows = operator_network::project("api", &manifest, true, &selected, 0).unwrap();
    assert_eq!(rows[0]["allocated"], false);
    assert_eq!(rows[1]["allocated"], false);
    assert_eq!(rows[2]["allocated"], true);
    let rows = operator_network::project("api", &manifest, false, &selected, 0).unwrap();
    assert!(rows.iter().all(|r| r["allocated"] == false));
}
#[test]
fn route_intent_does_not_claim_proxy_or_service_health() {
    let manifest = json!({"endpoints":[{"id":"web","kind":"network","protocol":"https","exposure":"public","port":{"default":8443}}]});
    let rows = operator_routes::project("api", &manifest, false, 2).unwrap();
    assert_eq!(rows[0]["provider"], "traefik");
    assert_eq!(rows[0]["state"], "active");
    assert_eq!(rows[0]["intentOnly"], true);
    assert_eq!(rows[0]["runtimeRunning"], false);
    assert!(rows[0].get("healthy").is_none());
    assert!(rows[0].get("listening").is_none());
}
#[test]
fn malformed_sources_and_private_metadata_remain_closed() {
    for manifest in [
        json!({"ports":{"x":65536}}),
        json!({"ports":{"x":-1}}),
        json!({"ports":{"x":80.5}}),
        json!({"endpoints":[{"id":"x","kind":"network"},{"id":"x","kind":"url"}]}),
    ] {
        assert!(operator_network::project("api", &manifest, false, &BTreeMap::new(), 0).is_none());
    }
    let manifest = json!({"endpoints":[{"id":"password-PRIVATE","label":"/tmp/PRIVATE","kind":"url","url":"https://example.test/?access_token=PRIVATE"}]});
    let values = json!([
        operator_network::project("api", &manifest, false, &BTreeMap::new(), 0).unwrap(),
        operator_routes::project("api", &manifest, false, 0).unwrap()
    ]);
    assert!(!values.to_string().contains("PRIVATE"));
    assert!(!values.to_string().contains("/tmp"));
}

#[test]
fn real_owned_ports_are_distinct_from_listening_and_reads_do_not_write() {
    use lasso_native::runtime::{Request, Runtime};
    use std::{fs, net::TcpListener, path::Path};
    let directory = tempfile::tempdir().unwrap();
    let workspace = directory.path().join("workspace");
    drop(lasso_state::create_private_workspace(&workspace).unwrap());
    let catalog = directory.path().join("catalog");
    fs::create_dir_all(catalog.join("api")).unwrap();
    let first = TcpListener::bind("127.0.0.1:0").unwrap();
    let second = TcpListener::bind("127.0.0.1:0").unwrap();
    let (a, b) = (first.local_addr().unwrap(), second.local_addr().unwrap());
    assert_ne!(a, b);
    let bin = Path::new(env!("CARGO_BIN_EXE_lasso-gateway"))
        .parent()
        .unwrap();
    let tool = |name: &str| {
        bin.join(format!(
            "lasso-process-{name}{}",
            std::env::consts::EXE_SUFFIX
        ))
    };
    fs::write(catalog.join("api/service.json"),json!({"id":"api","name":"Generated","executable":tool("fixture"),"args":["sleep"],"ports":{"first":a.port(),"second":b.port()}}).to_string()).unwrap();
    drop(first);
    drop(second);
    let mut runtime = Runtime::open(&workspace, &catalog, &tool("custodian")).unwrap();
    assert!(runtime.owned_network_ports("api").is_none());
    runtime
        .dispatch(Request {
            action: "start".into(),
            service_id: Some("api".into()),
            offline: true,
            generation: Some(runtime.revision()),
        })
        .unwrap();
    let state = runtime
        .dispatch(Request {
            action: "status".into(),
            service_id: Some("api".into()),
            offline: true,
            generation: None,
        })
        .unwrap();
    assert_eq!(state["running"], true);
    let file = workspace.join(".service-lasso/native-state/state.json");
    let before = fs::read(&file).unwrap();
    let selected = runtime.owned_network_ports("api").unwrap();
    assert_eq!(selected.len(), 2);
    assert!(selected.contains(&a) && selected.contains(&b));
    assert!(runtime.owned_network_ports("absent").is_none());
    let rows = operator_network::rows(&runtime, &[json!({"id":"api","lifecycle":state})]).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["endpointId"], "first");
    assert_eq!(rows[0]["port"], a.port());
    assert_eq!(rows[1]["endpointId"], "second");
    assert_eq!(rows[1]["port"], b.port());
    assert!(
        rows.iter()
            .all(|r| r["allocated"] == true && r.get("listening").is_none())
    );
    assert_eq!(fs::read(file).unwrap(), before);
    // The generated sleep process owns the selected configuration but opens no sockets.
    drop(TcpListener::bind(a).unwrap());
    drop(TcpListener::bind(b).unwrap());
    runtime.shutdown().unwrap();
    assert!(runtime.owned_network_ports("api").is_none());
}
