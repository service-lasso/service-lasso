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
