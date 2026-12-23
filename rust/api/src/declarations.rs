//! Declaration-only MCP metadata. No environment reads, Broker calls or value lookup.
use lasso_engine_prototype::locale;
use regex::Regex;
use serde_json::{Value as V, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};
static SELECTOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$\{([^}]+)\}").unwrap());
static REFERENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9_-]*\.[A-Za-z0-9_.-]+$").unwrap());
static LOCAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(^|[_\-.])(SECRET|TOKEN|PASSWORD|PASS|KEY|CREDENTIAL|CREDENTIALS)([_\-.]|$)")
        .unwrap()
});
fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}
fn items(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn allows(v: &V, s: &str) -> bool {
    items(v).is_empty() || items(v).iter().any(|value| value == s)
}
fn sort(rows: &mut [V]) {
    rows.sort_by(|a, b| {
        ["status", "ref", "location"]
            .iter()
            .map(|k| locale(a[k].as_str().unwrap_or(""), b[k].as_str().unwrap_or("")))
            .find(|o| !o.is_eq())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}
struct Audit<'a> {
    broker: &'a V,
    declared: BTreeSet<String>,
    rows: Vec<V>,
}
impl Audit<'_> {
    fn record(
        &mut self,
        key: &str,
        source: &str,
        location: &str,
        declaration: Option<&V>,
    ) -> Option<()> {
        if !identifier(key) || self.rows.len() >= 512 {
            return None;
        }
        let parsed = REFERENCE
            .is_match(key)
            .then(|| key.split_once('.'))
            .flatten();
        if declaration.is_some() {
            self.declared.insert(key.to_owned());
        }
        let (status, reason) = if parsed.is_none() {
            (
                "malformed",
                "Reference is secret-shaped but is not a supported broker ref in namespace.key form.",
            )
        } else if self.declared.contains(key) {
            (
                "present",
                "Broker reference is declared in the service manifest.",
            )
        } else {
            (
                "missing",
                "Broker selector is used but not declared in broker imports, exports, or writeback policy.",
            )
        };
        let (assignment, explanation) = if let Some((ns, _)) = parsed
            && source == "broker.import"
        {
            let policy = &self.broker["accessPolicy"];
            let ns = declaration
                .and_then(|d| d["namespace"].as_str())
                .unwrap_or(ns);
            if policy.is_null() {
                (
                    "missing",
                    "No broker.accessPolicy assignment declares resolve access for this import.",
                )
            } else if items(&policy["grants"]).iter().any(|g| {
                g["namespace"] == ns
                    && items(&g["operations"]).iter().any(|v| v == "resolve")
                    && allows(&g["refs"], key)
            }) {
                (
                    "allowed",
                    "broker.accessPolicy grants resolve access for this namespace/ref.",
                )
            } else {
                (
                    "missing",
                    "broker.accessPolicy is present but does not grant resolve access for this namespace/ref.",
                )
            }
        } else {
            (
                "not_applicable",
                "Resolve access policy applies to declared broker imports only.",
            )
        };
        self.rows.push(json!({"ref":key,"namespace":parsed.map(|p|p.0),"key":parsed.map(|p|p.1),"source":source,"location":location,
            "status":status,"reason":reason,"required":declaration.is_none_or(|d|d["required"]!=false),
            "accessPolicy":{"operation":"resolve","status":assignment,"reason":explanation}}));
        Some(())
    }
    fn selectors(&mut self, v: &V, source: &str, location: &str) -> Option<()> {
        if let Some(list) = v.as_array() {
            for (i, item) in list.iter().enumerate() {
                self.selectors(item, source, &format!("{location}[{i}]"))?;
            }
        } else if let Some(text) = v.as_str() {
            for token in SELECTOR.captures_iter(text) {
                let key = token[1].trim();
                if REFERENCE.is_match(key) || LOCAL.is_match(key) {
                    self.record(key, source, location, None)?
                }
            }
        }
        Some(())
    }
}
fn readiness(w: &V, row: &V) -> V {
    let key = row["ref"].as_str().unwrap();
    let ns = row["namespace"].as_str().unwrap_or("");
    let allowed = items(&w["generatedSecrets"])
        .iter()
        .any(|g| g["ref"] == key && g["operation"] == "rotate")
        || (items(&w["allowedOperations"]).iter().any(|v| v == "rotate")
            && allows(&w["allowedRefs"], key)
            && allows(&w["allowedNamespaces"], ns));
    let (policy, policy_reason) = match row["status"].as_str() {
        Some("missing") => (
            "missing",
            "Reference is used but not declared in broker policy.",
        ),
        Some("malformed") => (
            "malformed",
            "Reference is not in supported namespace.key form.",
        ),
        _ => ("declared", "Reference is declared in broker policy."),
    };
    let (status, capability, reason, blocker) = if policy != "declared" {
        let (s, b) = if policy == "missing" {
            ("needs_policy", "missing_broker_policy")
        } else {
            ("blocked", "malformed_ref")
        };
        (
            s,
            "blocked",
            "Rotation capability cannot be evaluated until the reference policy is valid.",
            b,
        )
    } else if allowed {
        (
            "needs_auth_check",
            "supported",
            "The service manifest declares rotate writeback capability for this reference.",
            "provider_auth_requirement_unknown",
        )
    } else if !w.is_null() {
        (
            "needs_capability",
            "unsupported",
            "The service manifest has broker writeback policy but does not allow rotate for this reference.",
            "rotation_capability_not_declared",
        )
    } else {
        (
            "needs_capability",
            "unknown",
            "No provider rotation capability is declared in the service manifest.",
            "rotation_capability_unknown",
        )
    };
    let (auth, auth_reason) = match capability {
        "blocked" => (
            "blocked",
            "Provider auth requirement cannot be evaluated until policy and capability blockers are cleared.",
        ),
        "supported" => (
            "unknown",
            "Core manifests do not carry live provider auth state; the Secrets Broker must confirm reconnect requirements before rotation.",
        ),
        _ => (
            "unknown",
            "Provider auth requirement is unknown because rotation capability is not declared.",
        ),
    };
    json!({"ref":key,"namespace":row["namespace"],"key":row["key"],"status":status,
        "policy":{"status":policy,"reason":policy_reason},"providerCapability":{"operation":"rotate","status":capability,"reason":reason},
        "authRequirement":{"status":auth,"reason":auth_reason},"blockers":[blocker]})
}
pub fn project(id: &str, m: &V) -> Option<V> {
    let b = &m["broker"];
    let mut audit = Audit {
        broker: b,
        declared: BTreeSet::new(),
        rows: vec![],
    };
    for (list, source, path) in [
        (&b["imports"], "broker.import", "broker.imports"),
        (&b["exports"], "broker.export", "broker.exports"),
        (
            &b["writeback"]["generatedSecrets"],
            "broker.writeback",
            "broker.writeback.generatedSecrets",
        ),
    ] {
        for (i, entry) in items(list).iter().enumerate() {
            audit.record(
                entry["ref"].as_str()?,
                source,
                &format!("{path}[{i}].ref"),
                Some(entry),
            )?;
            if source != "broker.import" {
                audit.selectors(&entry["source"], source, &format!("{path}[{i}].source"))?
            }
        }
    }
    for field in ["env", "globalenv"] {
        if let Some(map) = m[field].as_object() {
            for (key, value) in map {
                if !identifier(key) {
                    return None;
                }
                audit.selectors(value, field, &format!("{field}.{key}"))?;
            }
        }
    }
    for field in ["install", "config", "broker"] {
        for (i, file) in items(&m[field]["files"]).iter().enumerate() {
            audit.selectors(
                &file["content"],
                if field == "broker" {
                    "broker.files"
                } else {
                    field
                },
                &format!("{field}.files[{i}].content"),
            )?;
        }
    }
    let mut summary = json!({"present":0,"missing":0,"malformed":0});
    let mut group = BTreeMap::new();
    sort(&mut audit.rows);
    for row in &audit.rows {
        let key = row["status"].as_str()?;
        summary[key] = json!(summary[key].as_u64()? + 1);
        group.entry(row["ref"].as_str()?).or_insert(row);
    }
    let mut rotation: Vec<_> = group
        .values()
        .map(|v| readiness(&b["writeback"], v))
        .collect();
    sort(&mut rotation);
    Some(json!({"serviceId":id,"summary":summary,"references":audit.rows,"rotation":rotation}))
}
