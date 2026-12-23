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
