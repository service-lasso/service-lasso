//! Pure template upgrade compatibility projection. No discovery or execution authority.
use anyhow::{Context, Result, ensure};
use chrono::{Duration, NaiveDate};
use lasso_engine_prototype::locale;
use serde::Deserialize;
use serde_json::{Value as V, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
    sync::OnceLock,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub current_core_root: String,
    pub target_services_root: String,
    pub current_services: Vec<V>,
    pub target_services: Vec<V>,
}
fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}')
}
fn text(v: &V) -> Option<&str> {
    v.as_str().map(trim).filter(|s| !s.is_empty())
}
fn tag(m: &V) -> Option<&str> {
    text(&m["artifact"]["source"]["tag"]).or_else(|| text(&m["artifact"]["source"]["channel"]))
}
fn repo(m: &V) -> Option<&str> {
    text(&m["artifact"]["source"]["repo"])
}
fn platforms(m: &V) -> Vec<String> {
    let mut values = m["artifact"]["platforms"]
        .as_object()
        .map(|o| {
            o.keys()
                .filter(|s| !trim(s).is_empty())
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    values.sort_by(|a, b| locale(a, b));
    values
}
fn description(m: &V) -> V {
    let mut out = json!({});
    if let Some(v) = repo(m) {
        out["sourceRepo"] = json!(v);
    }
    if let Some(v) = tag(m) {
        out["releaseTag"] = json!(v);
    }
    if let Some(v) = m.get("version") {
        out["version"] = v.clone();
    }
    out["platforms"] = json!(platforms(m));
    out
}
fn finding(
    kind: &str,
    severity: &str,
    id: &str,
    current: Option<&V>,
    target: Option<&V>,
    hint: String,
) -> V {
    let mut row = json!({"kind":kind,"severity":severity,"serviceId":id});
    if let Some(m) = current {
        row["current"] = description(m);
    }
    if let Some(m) = target {
        row["target"] = description(m);
    }
    row["hint"] = json!(hint);
    row["message"] = json!(hint);
    row
}
fn date(tag: &str) -> Option<NaiveDate> {
    static PATTERN: OnceLock<regex::Regex> = OnceLock::new();
    let captures = PATTERN
        .get_or_init(|| {
            regex::Regex::new(r"^([0-9]{4})\.([0-9]{1,2})\.([0-9]{1,2})-([0-9A-Za-z]+)$").unwrap()
        })
        .captures(tag)?;
    let year: i32 = captures[1].parse().ok()?;
    let year = if year <= 99 { year + 1900 } else { year };
    let month = captures[2].parse::<i32>().ok()? - 1;
    let day = captures[3].parse::<i64>().ok()?;
    NaiveDate::from_ymd_opt(
        year + month.div_euclid(12),
        (month.rem_euclid(12) + 1) as u32,
        1,
    )?
    .checked_add_signed(Duration::days(day - 1))
}
fn newer(current: &str, target: &str) -> bool {
    match (date(current), date(target)) {
        (Some(a), Some(b)) => b > a,
        _ => false,
    }
}
fn resolved(value: &str) -> Result<String> {
    let path = if Path::new(value).is_absolute() {
        PathBuf::from(value)
    } else {
        std::env::current_dir()?.join(value)
    };
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => (),
            _ => out.push(c.as_os_str()),
        }
    }
    Ok(out.to_str().context("unsupported root spelling")?.into())
}
fn validate(rows: &[V]) -> Result<()> {
    ensure!(rows.len() <= 1000, "template inventory limit");
    let mut ids = BTreeSet::new();
    for m in rows {
        let id = m["id"].as_str().context("template identity required")?;
        ensure!(
            m.is_object()
                && !id.is_empty()
                && id.len() <= 128
                && !id.chars().any(char::is_control)
                && ids.insert(id)
                && m["name"].as_str().is_some_and(|s| s.len() <= 256),
            "invalid template identity"
        );
        for key in ["role", "version", "execservice"] {
            ensure!(
                m.get(key)
                    .is_none_or(|v| v.as_str().is_some_and(|s| s.len() <= 4096)),
                "invalid template text"
            );
        }
        if let Some(a) = m.get("artifact") {
            ensure!(a.is_object(), "invalid template artifact");
            if let Some(source) = a.get("source") {
                ensure!(source.is_object(), "invalid template source");
                for key in ["repo", "tag", "channel"] {
                    ensure!(
                        source
                            .get(key)
                            .is_none_or(|v| v.as_str().is_some_and(|s| s.len() <= 4096)),
                        "invalid template pin"
                    );
                }
            }
            ensure!(
                a.get("platforms").is_none_or(|p| p
                    .as_object()
                    .is_some_and(|o| o.len() <= 128 && o.keys().all(|s| s.len() <= 128))),
                "invalid template platforms"
            );
        }
        if let Some(setup) = m.get("setup") {
            ensure!(setup.is_object(), "invalid template setup");
            if let Some(steps) = setup.get("steps") {
                let steps = steps.as_object().context("invalid template steps")?;
                ensure!(steps.len() <= 256, "template step limit");
                for step in steps.values() {
                    ensure!(
                        step.is_object()
                            && step
                                .get("execservice")
                                .is_none_or(|v| v.as_str().is_some_and(|s| s.len() <= 128)),
                        "invalid template step provider"
                    );
                }
            }
        }
    }
    Ok(())
}
/// Mirrors the canonical immutable comparison. Findings are diagnostic only.
pub fn report(request: &Request) -> Result<V> {
    validate(&request.current_services)?;
    validate(&request.target_services)?;
    ensure!(
        request.current_core_root.len() <= 32768 && request.target_services_root.len() <= 32768,
        "template root limit"
    );
    ensure!(
        serde_json::to_vec(&request.current_services)?.len()
            + serde_json::to_vec(&request.target_services)?.len()
            <= 4 * 1024 * 1024,
        "template input limit"
    );
    let mut current = request
        .current_services
        .iter()
        .filter(|m| m["role"] == "provider")
        .collect::<Vec<_>>();
    current.sort_by(|a, b| locale(a["id"].as_str().unwrap(), b["id"].as_str().unwrap()));
    let targets = request
        .target_services
        .iter()
        .map(|m| (m["id"].as_str().unwrap(), m))
        .collect::<BTreeMap<_, _>>();
    let expected = current
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect::<BTreeSet<_>>();
    let mut references = BTreeSet::new();
    for m in &request.target_services {
        if let Some(id) = m["execservice"].as_str().filter(|s| !s.is_empty()) {
            references.insert(id);
        }
        if let Some(steps) = m["setup"]["steps"].as_object() {
            for step in steps.values() {
                if let Some(id) = step["execservice"].as_str().filter(|s| !s.is_empty()) {
                    references.insert(id);
                }
            }
        }
    }
    let mut findings = Vec::new();
    for source in &current {
        let id = source["id"].as_str().unwrap();
        let Some(target) = targets.get(id) else {
            let required = references.contains(id);
            findings.push(finding(if required {"missing-required-provider"} else {"missing-optional-provider"},if required {"error"} else {"warning"},id,Some(source),None,
                if required {format!("Add {id}; at least one target service references it as an execution provider.")} else {format!("Consider adding current optional provider {id} so the inventory can adopt newer Service Lasso provider capabilities.")}));
            continue;
        };
        let mut add = |kind, severity, hint| {
            findings.push(finding(
                kind,
                severity,
                id,
                Some(source),
                Some(target),
                hint,
            ))
        };
        if target["role"] != "provider" {
            add(
                "provider-role-mismatch",
                "error",
                format!(
                    "Keep {id} as a provider-role manifest when adopting current core provider expectations."
                ),
            );
        }
        if source.get("artifact").is_some() && target.get("artifact").is_none() {
            add(
                "provider-artifact-missing",
                "error",
                format!(
                    "Copy the current {id} release artifact block before relying on this inventory for upgrades."
                ),
            );
        }
        if let (Some(a), Some(b)) = (repo(source), repo(target))
            && a != b
        {
            add(
                "provider-source-mismatch",
                "error",
                format!("Review {id}; the target manifest points at {b} instead of {a}."),
            );
        }
        if let (Some(a), Some(b)) = (tag(source), tag(target))
            && a != b
        {
            let stale = newer(b, a);
            add(
                if stale {
                    "provider-release-stale"
                } else {
                    "provider-release-drift"
                },
                "warning",
                if stale {
                    format!("Update {id} from {b} to the current core pin {a}.")
                } else {
                    format!(
                        "Review {id}; the target pin {b} differs from the current core pin {a}."
                    )
                },
            );
        }
        if let (Some(a), Some(b)) = (
            source["version"].as_str().filter(|s| !s.is_empty()),
            target["version"].as_str().filter(|s| !s.is_empty()),
        ) && a != b
        {
            add(
                "provider-version-drift",
                "warning",
                format!("Review {id} runtime version drift: target {b}, current {a}."),
            );
        }
        let target_platforms = platforms(target);
        let missing = platforms(source)
            .into_iter()
            .filter(|p| !target_platforms.contains(p))
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            add(
                "provider-platform-gap",
                "warning",
                format!(
                    "Add {id} platform entries missing from the target inventory: {}.",
                    missing.join(", ")
                ),
            );
        }
    }
    for id in references {
        if !targets.contains_key(id) && !expected.contains(id) {
            findings.push(finding("unknown-provider-reference","warning",id,None,None,format!("Target inventory references provider {id}, but no matching provider manifest was discovered in the target or current core inventory.")));
        }
    }
    let rank = |v: &V| {
        if v["severity"] == "error" {
            3
        } else if v["severity"] == "warning" {
            2
        } else {
            1
        }
    };
    findings.sort_by(|a, b| {
        rank(b)
            .cmp(&rank(a))
            .then_with(|| {
                locale(
                    a["serviceId"].as_str().unwrap(),
                    b["serviceId"].as_str().unwrap(),
                )
            })
            .then_with(|| locale(a["kind"].as_str().unwrap(), b["kind"].as_str().unwrap()))
    });
    let providers = current.iter().map(|m| {
        let id = m["id"].as_str().unwrap();
        let rows = findings.iter().filter(|f| f["serviceId"] == id).collect::<Vec<_>>();
        let status = if rows.iter().any(|r| matches!(r["kind"].as_str(),Some("missing-optional-provider"|"missing-required-provider"))) {"missing"} else if rows.iter().any(|r| r["severity"] == "error") {"incompatible"} else if rows.iter().any(|r| r["kind"] == "provider-release-stale") {"stale"} else if !rows.is_empty() {"drifted"} else {"current"};
        json!({"serviceId":id,"currentReleaseTag":tag(m),"targetReleaseTag":targets.get(id).and_then(|m| tag(m)),"status":status})
    }).collect::<Vec<_>>();
    let count = |field: &str, value: &str| findings.iter().filter(|r| r[field] == value).count();
    let errors = count("severity", "error");
    let warnings = count("severity", "warning");
    let result = json!({"ok":errors == 0,"status":if errors>0 {"blocked"} else if warnings>0 {"upgrade-advised"} else {"compatible"},"currentCoreRoot":resolved(&request.current_core_root)?,"targetServicesRoot":resolved(&request.target_services_root)?,"checkedProviders":current.len(),"targetServices":request.target_services.len(),"providers":providers,"findings":findings,"summary":{"errors":errors,"warnings":warnings,"info":count("severity","info"),"missingOptionalProviders":count("kind","missing-optional-provider"),"stalePins":count("kind","provider-release-stale"),"incompatibleProviders":errors}});
    ensure!(
        serde_json::to_vec(&result)?.len() <= 4 * 1024 * 1024,
        "template output limit"
    );
    Ok(result)
}
