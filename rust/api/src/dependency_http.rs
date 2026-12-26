//! Read only the authorized public snapshot. Never project manifest contents.
use super::{Decision, Query};
use lasso_engine_prototype::locale;
use serde_json::{Value as V, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

fn segment(raw: &str) -> Option<String> {
    let mut bytes = raw.bytes();
    let mut id = Vec::new();
    while let Some(c) = bytes.next() {
        id.push(if c == b'%' {
            let a = char::from(bytes.next()?).to_digit(16)?;
            let b = char::from(bytes.next()?).to_digit(16)?;
            (a * 16 + b) as u8
        } else {
            c
        });
    }
    let id = String::from_utf8(id).ok()?;
    lasso_native::manifest::part(&id).ok()?;
    Some(id)
}

pub(super) fn read(q: &Query, path: &str) -> Option<Decision> {
    if path == "/api/diagnostics/dependencies" {
        return Some(readiness(q));
    }
    let target = if path == "/api/dependencies" {
        None
    } else {
        let raw = path
            .strip_prefix("/api/dependencies/")?
            .strip_suffix("/dependents")?;
        let Some(id) = segment(raw) else {
            return Some(q.reject(400, "invalid_service_id"));
        };
        Some(id)
    };
    let by_id: BTreeMap<_, _> = q
        .services
        .iter()
        .filter_map(|s| Some((s["id"].as_str()?, s)))
        .collect();
    let mut keys = by_id.keys().copied().collect::<Vec<_>>();
    keys.sort_by(|a, b| locale(a, b));
    let mut reverse: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut edges = Vec::new();
    for &to in &keys {
        let deps = by_id[to]["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(V::as_str)
            .collect::<Vec<_>>();
        // The supervisor resolves providers and orders dependencies by serviceorder.
        for from in deps {
            reverse.entry(from).or_default().push(to);
            if target.is_none() {
                edges.push(json!({"from":from,"to":to}));
            }
        }
    }
    let Some(id) = target else {
        let nodes = keys
            .iter()
            .map(|k| json!({"id":k,"name":by_id[k]["name"]}))
            .collect::<Vec<_>>();
        return Some(q.response(200, json!({"dependencies":{"nodes":nodes,"edges":edges}})));
    };
    let name = |k: &str| by_id.get(k).map(|s| &s["name"]);
    let mut visited = BTreeSet::from([id.as_str()]);
    let mut queue = VecDeque::from([vec![id.as_str()]]);
    let mut paths = Vec::new();
    let mut count = 0;
    while let Some(path) = queue.pop_front() {
        for &next in reverse.get(path.last()?).into_iter().flatten() {
            if visited.insert(next) {
                count += path.len();
                if count > 4096 {
                    return Some(q.reject(413, "dependency_path_limit"));
                }
                let mut chain = path.clone();
                chain.push(next);
                queue.push_back(chain.clone());
                paths.push((next, chain));
            }
        }
    }
    paths.sort_by(|(a, x), (b, y)| x.len().cmp(&y.len()).then_with(|| locale(a, b)));
    let direct = paths.iter().filter(|(_, path)| path.len() == 2).count();
    let dependents=paths.iter().map(|(key,path)|{
        let depth=path.len()-1;
        let blocked=path[..depth].iter().map(|k|json!({"id":k,"name":name(k),"missing":!by_id.contains_key(k)})).collect::<Vec<_>>();
        json!({"id":key,"name":name(key),"relation":if depth==1{"direct"}else{"transitive"},"depth":depth,"path":path,"blockedBy":blocked})
    }).collect::<Vec<_>>();
    let exists = by_id.contains_key(id.as_str());
    Some(q.response(200,json!({"dependencies":{"target":{"id":id,"name":name(&id),"exists":exists},"dependents":dependents,
        "summary":{"total":paths.len(),"direct":direct,"transitive":paths.len()-direct,"missingTarget":!exists}}})))
}

#[test]
fn excessive_reverse_paths_return_a_bounded_error() {
    let q = Query {
        epoch: 1,
        revision: 1,
        request_id: "limit".into(),
        role: super::Role::Observer,
        method: "GET".into(),
        target: "/api/dependencies/n0/dependents".into(),
        body: V::Null,
        digest: String::new(),
        binding: String::new(),
        audit: vec![],
        services: (0..100)
            .map(|i| {
                json!({"id":format!("n{i}"),"name":"test",
          "dependencies":if i==0 {vec![]} else {vec![format!("n{}",i-1)]}})
            })
            .collect(),
    };
    let d = q.decide().unwrap();
    assert_eq!(d.status, 413);
    assert_eq!(d.result["code"], "dependency_path_limit");
    assert!(d.effect.is_none());
}

/// Use the same dependency decisions as MCP, then reconstruct only the public
/// REST fields. The policy worker cannot probe ports or read service files.
fn readiness(q: &Query) -> Decision {
    if !matches!(q.role, super::Role::Admin | super::Role::Observer) {
        return q.reject(403, "permission_denied");
    }
    let mut projected = json!({});
    super::dependencies::project(q, None, &mut projected);
    let by_id = q
        .services
        .iter()
        .filter_map(|s| Some((s["id"].as_str()?, s)))
        .collect::<BTreeMap<_, _>>();
    let mut rows = Vec::new();
    for row in projected["services"].as_array().into_iter().flatten() {
        let Some(s) = row["serviceId"].as_str().and_then(|id| by_id.get(id)) else {
            return q.reject(503, "source_unavailable");
        };
        let state = &s["lifecycle"];
        let running = state["running"] == true;
        let ready = state["installed"] == true && state["configured"] == true;
        let health = match s["diagnosticProfile"].as_str() {
            Some("provider") => json!({"type":"provider","healthy":ready,"detail":if ready {
                "Provider is installed/configured and does not require a managed daemon process."
            } else {"Provider is not installed/configured yet."}}),
            Some("process") => {
                let detail = if running {
                    state["pid"].as_u64().map_or_else(
                        || "Service is marked running.".into(),
                        |pid| format!("Service is running with pid {pid}."),
                    )
                } else {
                    "Service is not running.".to_owned()
                };
                if let Some(checks) = s["processChecks"].as_array() {
                    let failed = checks
                        .iter()
                        .filter(|c| {
                            c["required"] == true && (!running || c["actual"] != c["expected"])
                        })
                        .filter_map(|c| c["id"].as_str())
                        .collect::<Vec<_>>();
                    let summary = if failed.is_empty() {
                        "All required healthchecks passed.".to_owned()
                    } else {
                        format!("Required healthcheck(s) failed: {}.", failed.join(", "))
                    };
                    let rows = checks
                        .iter()
                        .map(|c| {
                            if let (Some(actual), Some(expected)) =
                                (c["actual"].as_u64(), c["expected"].as_u64())
                            {
                                let passed = actual == expected;
                                let message = if passed {
                                    format!("HTTP healthcheck returned expected status {expected}.")
                                } else {
                                    format!(
                                        "HTTP healthcheck returned {actual}, expected {expected}."
                                    )
                                };
                                return json!({"id":c["id"],"type":"http","required":true,
                                    "healthy":passed,"attempts":1,"detail":message});
                            }
                            json!({"id":c["id"],"type":"process",
                        "required":c["required"],"healthy":running,"attempts":1,"detail":detail})
                        })
                        .collect::<Vec<_>>();
                    json!({"type":"aggregate","healthy":failed.is_empty(),"detail":summary,"checks":rows})
                } else {
                    json!({"type":"process","healthy":running,"detail":detail})
                }
            }
            _ => return q.reject(503, "diagnostic_profile_unavailable"),
        };
        let deps = row["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|dep| {
                let id = dep["serviceId"].as_str().unwrap_or_default();
                let name = by_id.get(id).and_then(|v| v["name"].as_str()).unwrap_or(id);
                json!({
                    "id":id, "name":name, "ready":dep["ready"],
                    "readiness":dep["readiness"], "blockingReason":dep["blockingReason"]
                })
            })
            .collect::<Vec<_>>();
        let mut reverse = row["dependents"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(V::as_str)
            .collect::<Vec<_>>();
        reverse.sort_by(|a, b| locale(a, b));
        let endpoints=s["ports"].as_object().into_iter().flat_map(|ports|ports.iter())
            .map(|(label,port)|json!({"label":label,"url":format!("tcp://127.0.0.1:{port}/"),"port":port}))
            .collect::<Vec<_>>();
        rows.push(json!({"id":s["id"],"name":s["name"],"enabled":s["enabled"],
            "installed":state["installed"],"configured":state["configured"],"running":running,
            "readiness":row["readiness"],"blockingReason":row["blockingReason"],
            "blockers":row["blockers"],"nextAction":row["nextAction"],
            "dependencies":deps,"dependents":reverse,"ports":s["ports"],"endpoints":endpoints,"health":health}));
    }
    rows.sort_by(|a, b| {
        locale(
            a["id"].as_str().unwrap_or_default(),
            b["id"].as_str().unwrap_or_default(),
        )
    });
    q.response(
        200,
        json!({"diagnostics":{"summary":projected["summary"],"services":rows}}),
    )
}

#[test]
fn dependency_diagnostics_preserve_parent_blockers_and_refuse_unavailable_facts() {
    let service = |id: &str, enabled: bool, deps: Vec<&str>| {
        json!({
            "id":id,"name":id,"enabled":enabled,"dependencies":deps,"ports":{},
            "diagnosticProfile":"process","lifecycle":{"installed":true,"configured":true,"running":false}
        })
    };
    let mut q = Query {
        epoch: 1,
        revision: 1,
        request_id: "ready".into(),
        role: super::Role::Observer,
        method: "GET".into(),
        target: "/api/diagnostics/dependencies".into(),
        body: V::Null,
        digest: String::new(),
        binding: String::new(),
        audit: vec![],
        services: vec![service("z", false, vec![]), service("a", true, vec!["z"])],
    };
    let d = q.decide().unwrap();
    assert_eq!(d.status, 200);
    assert!(d.effect.is_none());
    let diag = &d.result["diagnostics"];
    assert_eq!(diag["summary"]["disabledServices"], 1);
    assert_eq!(
        diag["services"][0]["blockingReason"],
        "dependency_not_ready"
    );
    assert_eq!(
        diag["services"][0]["dependencies"][0]["readiness"],
        "disabled"
    );
    q.services[0]["diagnosticProfile"] = V::Null;
    assert_eq!(q.decide().unwrap().status, 503);
    q.role = super::Role::AuditReader;
    assert_eq!(readiness(&q).status, 403);
}
