//! Immutable planning prototype. No process control or workspace state access.
use icu_collator::{Collator, options::CollatorOptions};
use serde::Deserialize;
use serde_json::{Value as V, json};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::sync::OnceLock;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    #[serde(skip)]
    registry: OnceLock<HashMap<String, usize>>,
    pub schema_version: String,
    pub(crate) services: Vec<V>,
    pub platform: String,
    pub arch: String,
    pub service_id: Option<String>,
    pub provider_service_id: Option<String>,
    #[serde(default)]
    pub changed_endpoint_ids: Vec<String>,
}
pub type Result<T> = std::result::Result<T, String>;
pub fn string(v: &V) -> &str {
    v.as_str().unwrap_or("")
}
pub fn id(v: &V) -> &str {
    string(&v["id"])
}
pub fn name(v: &V) -> &str {
    string(&v["name"])
}
fn strings(v: &V) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(|s| string(s).to_owned()).collect())
        .unwrap_or_default()
}
fn ordinal(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}
pub fn locale(a: &str, b: &str) -> std::cmp::Ordering {
    static COLLATOR: OnceLock<icu_collator::CollatorBorrowed<'static>> = OnceLock::new();
    COLLATOR
        .get_or_init(|| {
            Collator::try_new(Default::default(), CollatorOptions::default())
                .expect("compiled ICU data")
        })
        .compare(a, b)
}
impl Request {
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != "service-lasso-rust-snapshot.v1" {
            return Err("Unsupported snapshot schemaVersion".into());
        }
        if self.services.len() > 1000 || self.platform.len() > 64 || self.arch.len() > 64 {
            return Err("Snapshot limits exceeded".into());
        }
        let mut ids = HashSet::new();
        for s in &self.services {
            if !s.is_object()
                || !s["id"].is_string()
                || !s["name"].is_string()
                || id(s).chars().any(char::is_control)
                || id(s).is_empty()
                || id(s).len() > 128
                || name(s).len() > 256
                || !ids.insert(id(s))
            {
                return Err("Invalid or duplicate service identity".into());
            }
            if s.get("depend_on").is_some_and(|v| {
                !v.is_array() || v.as_array().unwrap().iter().any(|x| !x.is_string())
            }) {
                return Err("Invalid depend_on".into());
            }
            for key in ["requires", "provides"] {
                if s.get(key).is_some_and(|v| {
                    !v.is_object() || v.as_object().unwrap().values().any(|x| !x.is_string())
                }) {
                    return Err(format!("Invalid {key}"));
                }
            }
        }
        Ok(())
    }
    pub fn get(&self, key: &str) -> Result<&V> {
        self.registry
            .get_or_init(|| {
                self.services
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (id(s).to_owned(), i))
                    .collect()
            })
            .get(key)
            .map(|i| &self.services[*i])
            .ok_or_else(|| format!("Unknown service id: {key}"))
    }
    fn order(&self, key: &str) -> f64 {
        self.get(key)
            .ok()
            .and_then(|s| {
                s.get("serviceorder")
                    .filter(|v| !v.is_null())
                    .or_else(|| s["execconfig"].get("serviceorder"))
            })
            .and_then(V::as_f64)
            .unwrap_or(9007199254740991.0)
    }
    fn sort(&self, ids: &mut [String]) {
        ids.sort_by(|a, b| {
            self.order(a)
                .partial_cmp(&self.order(b))
                .unwrap()
                .then_with(|| locale(a, b))
        })
    }
    fn providers(&self, key: &str) -> Result<Vec<V>> {
        let s = self.get(key)?;
        let mut result = Vec::new();
        if let Some(req) = s["requires"].as_object() {
            for (cap, raw) in req {
                let cap = cap.trim();
                let requirement = string(raw).trim();
                let mut candidates: Vec<_> = self
                    .services
                    .iter()
                    .filter(|p| {
                        p["enabled"] != false
                            && p["provides"][cap]
                                .as_str()
                                .is_some_and(|v| !v.trim().is_empty() && satisfies(v, requirement))
                    })
                    .collect();
                candidates.sort_by(|a, b| {
                    self.order(id(a))
                        .partial_cmp(&self.order(id(b)))
                        .unwrap()
                        .then_with(|| locale(id(a), id(b)))
                });
                let pins = strings(&s["depend_on"]);
                let pinned: Vec<_> = candidates
                    .iter()
                    .copied()
                    .filter(|p| pins.iter().any(|x| x == id(p)))
                    .collect();
                if !pinned.is_empty() {
                    candidates = pinned
                }
                if candidates.is_empty() {
                    return Err(format!(
                        "No installed provider satisfies capability \"{cap}\" required by \"{key}\" ({requirement})."
                    ));
                }
                if candidates.len() > 1 {
                    return Err(format!(
                        "Ambiguous provider capability \"{cap}\" required by \"{key}\": {}. Pin one provider with depend_on or remove duplicate providers.",
                        candidates
                            .iter()
                            .map(|s| id(s))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                result.push(json!({"capability":cap,"requirement":requirement,"serviceId":id(candidates[0]),"version":string(&candidates[0]["provides"][cap]).trim()}));
            }
        }
        result.sort_by(|a, b| locale(string(&a["capability"]), string(&b["capability"])));
        Ok(result)
    }
    pub fn dependencies(&self, key: &str) -> Result<Vec<String>> {
        self.resolved_dependencies(key).map(|(ids, _)| ids)
    }
    /// Both projections come from one provider selection, including explicit pins.
    pub fn resolved_dependencies(&self, key: &str) -> Result<(Vec<String>, Vec<V>)> {
        let s = self.get(key)?;
        let mut ids = strings(&s["depend_on"]);
        let providers = self.providers(key)?;
        ids.extend(providers.iter().map(|p| string(&p["serviceId"]).to_owned()));
        self.sort(&mut ids);
        let mut seen = HashSet::new();
        ids.retain(|id| seen.insert(id.clone()));
        Ok((ids, providers))
    }
    pub fn edges(&self) -> Result<Vec<V>> {
        let mut out = Vec::new();
        for s in &self.services {
            for dep in self.dependencies(id(s))? {
                out.push(json!({"from":dep,"to":id(s)}))
            }
        }
        Ok(out)
    }
    pub fn global(&self) -> Result<Vec<String>> {
        let count = self.services.len();
        let index: HashMap<&str, usize> = self
            .services
            .iter()
            .enumerate()
            .map(|(i, s)| (id(s), i))
            .collect();
        let orders: Vec<_> = self
            .services
            .iter()
            .map(|s| {
                s.get("serviceorder")
                    .filter(|v| !v.is_null())
                    .or_else(|| s["execconfig"].get("serviceorder"))
                    .and_then(V::as_f64)
                    .unwrap_or(9007199254740991.0)
            })
            .collect();
        // Equal collation keys share rank; insertion sequence preserves JS stable
        // ready-frontier sorting, including dependencies becoming ready later.
        let mut ranked: Vec<_> = (0..count).collect();
        let compare = |a: usize, b: usize| {
            orders[a]
                .partial_cmp(&orders[b])
                .unwrap()
                .then_with(|| locale(id(&self.services[a]), id(&self.services[b])))
        };
        ranked.sort_by(|a, b| compare(*a, *b));
        let mut rank = vec![0; count];
        let mut group = 0;
        for (pos, &i) in ranked.iter().enumerate() {
            if pos > 0 && !compare(ranked[pos - 1], i).is_eq() {
                group += 1;
            }
            rank[i] = group;
        }
        let mut indegrees = vec![0; count];
        let mut dependents = vec![Vec::new(); count];
        for (i, s) in self.services.iter().enumerate() {
            for dep in self.dependencies(id(s))? {
                let Some(&j) = index.get(dep.as_str()) else {
                    return Err(format!("Unknown service id: {dep}"));
                };
                indegrees[i] += 1;
                dependents[j].push(i);
            }
        }
        let mut ready = BinaryHeap::new();
        let mut sequence = 0usize;
        for i in 0..count {
            if indegrees[i] == 0 {
                ready.push(Reverse((rank[i], sequence, i)));
                sequence += 1;
            }
        }
        let mut ordered = Vec::with_capacity(count);
        while let Some(Reverse((_, _, i))) = ready.pop() {
            ordered.push(id(&self.services[i]).to_owned());
            for &j in &dependents[i] {
                indegrees[j] -= 1;
                if indegrees[j] == 0 {
                    ready.push(Reverse((rank[j], sequence, j)));
                    sequence += 1;
                }
            }
        }
        if ordered.len() != count {
            return Err("Dependency cycle detected while resolving global startup order.".into());
        }
        Ok(ordered)
    }

    pub fn startup(&self, key: &str) -> Result<Vec<String>> {
        fn visit(
            r: &Request,
            key: &str,
            target: &str,
            visiting: &mut HashSet<String>,
            visited: &mut HashSet<String>,
            out: &mut Vec<String>,
        ) -> Result<()> {
            if visited.contains(key) {
                return Ok(());
            }
            if !visiting.insert(key.into()) {
                return Err(format!(
                    "Dependency cycle detected while resolving startup order for \"{target}\"."
                ));
            }
            for dep in r.dependencies(key)? {
                visit(r, &dep, target, visiting, visited, out)?;
                if !out.contains(&dep) {
                    out.push(dep)
                }
            }
            visiting.remove(key);
            visited.insert(key.into());
            Ok(())
        }
        let mut out = Vec::new();
        visit(
            self,
            key,
            key,
            &mut HashSet::new(),
            &mut HashSet::new(),
            &mut out,
        )?;
        Ok(out)
    }
    fn dependent_ids(&self, key: &str) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for s in &self.services {
            if self.dependencies(id(s))?.iter().any(|x| x == key) {
                out.push(id(s).to_owned())
            }
        }
        out.sort_by(|a, b| locale(a, b));
        Ok(out)
    }
    pub fn reverse(&self, key: &str) -> Result<V> {
        let mut queue: VecDeque<Vec<String>> = self
            .dependent_ids(key)?
            .into_iter()
            .map(|x| vec![key.into(), x])
            .collect();
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        while let Some(path) = queue.pop_front() {
            let current = path.last().unwrap();
            if current == key || !seen.insert(current.clone()) {
                continue;
            }
            let s = self.get(current)?;
            let depth = path.len() - 1;
            result.push(json!({"id":current,"name":name(s),"relation":if depth==1{"direct"}else{"transitive"},"depth":depth,"path":path,"blockedBy":path[..path.len()-1].iter().map(|d|json!({"id":d,"name":self.get(d).ok().map(name),"missing":self.get(d).is_err()})).collect::<Vec<_>>()}));
            for next in self.dependent_ids(current)? {
                let mut p = path.clone();
                p.push(next);
                queue.push_back(p)
            }
        }
        result.sort_by(|a, b| {
            a["depth"]
                .as_u64()
                .cmp(&b["depth"].as_u64())
                .then_with(|| locale(string(&a["id"]), string(&b["id"])))
        });
        let direct = result.iter().filter(|x| x["depth"] == 1).count();
        Ok(
            json!({"target":{"id":key,"name":self.get(key).ok().map(name),"exists":self.get(key).is_ok()},"summary":{"total":result.len(),"direct":direct,"transitive":result.len()-direct,"missingTarget":self.get(key).is_err()},"dependents":result}),
        )
    }
    pub fn impact(&self, key: &str) -> Result<V> {
        let mut changed: Vec<_> = self
            .changed_endpoint_ids
            .iter()
            .map(|x| x.trim().to_owned())
            .filter(|x| !x.is_empty())
            .collect();
        changed.sort_by(|a, b| ordinal(a, b));
        changed.dedup();
        let reverse = self.reverse(key)?;
        let mut consumers = serde_json::Map::new();
        let mut impacted = HashSet::new();
        for d in reverse["dependents"].as_array().unwrap() {
            let sid = string(&d["id"]);
            let uses = selector_uses(self.get(sid)?, &changed);
            if !uses.is_empty() {
                consumers.insert(sid.into(), json!(uses));
                impacted.insert(sid.to_owned());
                for downstream in self.reverse(sid)?["dependents"].as_array().unwrap() {
                    impacted.insert(string(&downstream["id"]).to_owned());
                }
            }
        }
        let order = match self.global() {
            Ok(o) => o,
            Err(e) if e.starts_with("Unknown service id:") => {
                let mut o = self
                    .services
                    .iter()
                    .map(|s| id(s).into())
                    .collect::<Vec<_>>();
                self.sort(&mut o);
                o
            }
            Err(e) => {
                return Err(format!(
                    "Dependency cycle detected while resolving endpoint cutover impact for \"{key}\": {e}"
                ));
            }
        };
        let mut rows: Vec<_> = reverse["dependents"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| impacted.contains(string(&d["id"])))
            .cloned()
            .collect();
        rows.sort_by_key(|d| {
            order
                .iter()
                .position(|x| x == string(&d["id"]))
                .unwrap_or(usize::MAX)
        });
        for d in &mut rows {
            let sid = string(&d["id"]).to_owned();
            d.as_object_mut().unwrap().remove("blockedBy");
            d["selectorUses"] = consumers.get(&sid).cloned().unwrap_or(json!([]));
        }
        let mut ids = consumers.keys().cloned().collect::<Vec<_>>();
        ids.sort_by(|a, b| ordinal(a, b));
        Ok(
            json!({"providerServiceId":key,"changedEndpointIds":changed,"restartOrder":rows.iter().map(|d|d["id"].clone()).collect::<Vec<_>>(),"impactedServices":rows,"selectorConsumerIds":ids}),
        )
    }
    pub fn plan(&self) -> V {
        fn wrap<T: serde::Serialize>(v: Result<T>) -> V {
            match v {
                Ok(x) => json!({"ok":x}),
                Err(e) => json!({"error":e}),
            }
        }
        let platforms = self
            .services
            .iter()
            .map(|s| {
                let mut selected = V::Null;
                for key in [
                    format!("{}-{}", self.platform, self.arch),
                    self.platform.clone(),
                    "default".into(),
                ] {
                    if let Some(def) = s["artifact"]["platforms"].get(&key) {
                        if !def.is_null() && def != false {
                            selected = json!({"platformKey":key,"definition":def})
                        }
                        break;
                    }
                }
                json!({"id":id(s),"selection":selected})
            })
            .collect::<Vec<_>>();
        let global = self.global();
        let mut out = json!({"nodes":{"ok":self.services.iter().map(|s|json!({"id":id(s),"name":name(s)})).collect::<Vec<_>>()},"edges":wrap(self.edges()),"globalStartupOrder":wrap(global.clone()),"globalShutdownOrder":wrap(global.map(|mut o|{o.reverse();o})),"platforms":{"ok":platforms}});
        if let Some(key) = &self.service_id {
            out["startupOrder"] = wrap(self.startup(key));
            out["reverseDependencies"] = wrap(self.reverse(key));
            out["serviceDependencies"] = wrap((|| {
                let deps = self.dependencies(key)?;
                let providers = self.providers(key)?;
                let mut dependents = self.dependent_ids(key)?;
                dependents.sort_by(|a, b| ordinal(a, b));
                Ok(
                    json!({"dependencies":deps,"dependents":dependents,"providerRequirements":providers}),
                )
            })());
        }
        if let Some(key) = &self.provider_service_id {
            out["endpointCutoverImpact"] = wrap(self.impact(key));
        }
        out
    }
}
fn version(v: &str) -> Vec<f64> {
    v.trim_start_matches(['v', 'V'])
        .split(['.', '+', '-'])
        .filter_map(|p| {
            if p.trim().is_empty() {
                Some(0.0)
            } else {
                p.parse::<f64>().ok()
            }
        })
        .filter(|v| v.is_finite())
        .collect()
}
fn satisfies(v: &str, r: &str) -> bool {
    let r = r.trim();
    if r.is_empty() || r == "*" {
        return true;
    }
    let (op, req) = [">=", "<=", ">", "<", "="]
        .iter()
        .find_map(|op| r.strip_prefix(op).map(|rest| (*op, rest.trim())))
        .unwrap_or(("=", r));
    let a = version(v.trim());
    let b = version(req);
    let mut cmp = std::cmp::Ordering::Equal;
    for i in 0..a.len().max(b.len()) {
        cmp = a
            .get(i)
            .unwrap_or(&0.0)
            .partial_cmp(b.get(i).unwrap_or(&0.0))
            .unwrap();
        if !cmp.is_eq() {
            break;
        }
    }
    match op {
        ">=" => !cmp.is_lt(),
        "<=" => !cmp.is_gt(),
        ">" => cmp.is_gt(),
        "<" => cmp.is_lt(),
        _ => cmp.is_eq(),
    }
}
fn values(v: &V, out: &mut Vec<String>) {
    match v {
        V::String(s) => out.push(s.clone()),
        V::Array(a) => {
            for x in a {
                values(x, out)
            }
        }
        V::Object(o) => {
            for x in o.values() {
                values(x, out)
            }
        }
        _ => {}
    }
}
fn selector_uses(s: &V, changed: &[String]) -> Vec<V> {
    let mut groups = Vec::new();
    for k in ["env", "globalenv", "commandline", "args"] {
        groups.push((k, s[k].clone()))
    }
    groups.push((
        "urls",
        json!(
            s["urls"]
                .as_array()
                .unwrap_or(&vec![])
                .iter()
                .map(|u| u["url"].clone())
                .collect::<Vec<_>>()
        ),
    ));
    groups.push((
        "healthchecks",
        s.get("healthchecks")
            .cloned()
            .unwrap_or_else(|| json!([s["healthcheck"]])),
    ));
    for k in ["install", "config", "broker"] {
        let mut entries = Vec::new();
        if let Some(files) = s[k]["files"].as_array() {
            for f in files {
                entries.extend([f["path"].clone(), f["content"].clone()])
            }
        }
        if let Some(templates) = s[k]["templates"].as_array() {
            for t in templates {
                entries.push(t["target"].clone());
                if k == "broker" {
                    entries.push(t["source"].clone())
                }
            }
        }
        groups.push((k, json!(entries)));
    }
    for k in ["setup", "actions"] {
        let entries = if k == "setup" { &s[k]["steps"] } else { &s[k] };
        let mut selected = Vec::new();
        if let Some(o) = entries.as_object() {
            for step in o.values() {
                for field in ["args", "commandline", "env"] {
                    selected.push(step[field].clone())
                }
                if k == "actions" {
                    selected.push(step["command"].clone())
                }
            }
        }
        groups.push((k, json!(selected)));
    }
    let re = regex::Regex::new(r"\$\{([^}]+)\}").unwrap();
    let valid =
        regex::Regex::new(r"^endpoint\.([A-Za-z][A-Za-z0-9_:-]*)\.([A-Za-z][A-Za-z0-9_-]*)$")
            .unwrap();
    let mut result: Vec<V> = Vec::new();
    for (artifact, v) in groups {
        let mut texts = Vec::new();
        values(&v, &mut texts);
        for text in texts {
            for c in re.captures_iter(&text) {
                let selector = c[1].trim();
                if let Some(p) = valid.captures(selector) {
                    if !changed.is_empty() && !changed.iter().any(|x| x == &p[1]) {
                        continue;
                    }
                    if let Some(row) = result.iter_mut().find(|r| r["selector"] == selector) {
                        let a = row["artifacts"].as_array_mut().unwrap();
                        if !a.contains(&json!(artifact)) {
                            a.push(json!(artifact))
                        }
                    } else {
                        result.push(json!({"selector":selector,"endpointId":&p[1],"field":&p[2],"artifacts":[artifact]}))
                    }
                }
            }
        }
    }
    result.sort_by(|a, b| locale(string(&a["selector"]), string(&b["selector"])));
    result
}
pub mod server;
