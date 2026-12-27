//! Generated readiness observations only. No filesystem, process or Git capture.
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
const MAX_SERVICES: usize = 4096;
const NEXT_READY: &str =
    "Run `service-lasso start --json` or continue with the next automation step.";
#[derive(Default)]
pub struct Args {
    services: Option<String>,
    workspace: Option<String>,
    pub json: bool,
}
pub fn parse(argv: &[String]) -> Result<Args> {
    ensure!(
        argv.len() <= 64 && argv.iter().all(|v| v.len() <= 4096),
        "argv bound"
    );
    ensure!(
        argv.first().is_some_and(|v| v == "readiness") && argv.get(1).is_some_and(|v| v == "gate"),
        "readiness gate required"
    );
    let mut result = Args::default();
    let mut index = 2;
    while index < argv.len() {
        match argv[index].as_str() {
            "--json" => result.json = true,
            "--services-root" | "--workspace-root" => {
                let option = &argv[index];
                index += 1;
                let value = argv
                    .get(index)
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| anyhow::anyhow!("missing path option"))?;
                if option == "--services-root" {
                    result.services = Some(value.clone());
                } else {
                    result.workspace = Some(value.clone());
                }
            }
            _ => anyhow::bail!("unsupported readiness option"),
        }
        index += 1;
    }
    Ok(result)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Frame {
    cwd: String,
    #[serde(deserialize_with = "Option::deserialize")]
    default_services_root: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    services_root_environment: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    default_workspace_root: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    workspace_root_environment: Option<String>,
    generated_at: String,
    discovery: Discovery,
    git: Git,
}
fn limited<'de, D, T, const N: usize>(deserializer: D) -> std::result::Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Visitor<T, const N: usize>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const N: usize> serde::de::Visitor<'de> for Visitor<T, N> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            write!(f, "at most {N} observations")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            if seq.size_hint().is_some_and(|size| size > N) {
                return Err(serde::de::Error::custom("observation count"));
            }
            let mut rows = Vec::new();
            for _ in 0..N {
                let Some(row) = seq.next_element()? else {
                    return Ok(rows);
                };
                rows.push(row);
            }
            if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                return Err(serde::de::Error::custom("observation count"));
            }
            Ok(rows)
        }
    }
    deserializer.deserialize_seq(Visitor::<T, N>(std::marker::PhantomData))
}
fn services<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<Service>, D::Error> {
    limited::<D, Service, MAX_SERVICES>(d)
}
fn dependencies<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<String>, D::Error> {
    limited::<D, String, 256>(d)
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Discovery {
    Present {
        #[serde(deserialize_with = "services")]
        services: Vec<Service>,
    },
    Missing,
    Failed {
        message: String,
    },
    Unavailable,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Service {
    id: String,
    enabled: bool,
    provider: bool,
    #[serde(deserialize_with = "dependencies")]
    dependencies: Vec<String>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Git {
    Observed {
        #[serde(deserialize_with = "Option::deserialize")]
        root: Option<String>,
        #[serde(deserialize_with = "Option::deserialize")]
        branch: Option<String>,
        #[serde(deserialize_with = "Option::deserialize")]
        upstream: Option<String>,
        #[serde(deserialize_with = "Option::deserialize")]
        head: Option<String>,
        #[serde(deserialize_with = "Option::deserialize")]
        status: Option<String>,
    },
    Unavailable,
}
fn trim(value: &str) -> &str {
    value.trim_matches(|c:char| matches!(c,'\u{0009}'..='\u{000d}'|'\u{0020}'|'\u{00a0}'|'\u{1680}'|'\u{2000}'..='\u{200a}'|'\u{2028}'|'\u{2029}'|'\u{202f}'|'\u{205f}'|'\u{3000}'|'\u{feff}'))
}
fn bounded(value: &str, max: usize) -> bool {
    value.len() <= max && !value.chars().any(char::is_control)
}
fn path(value: &str, cwd: &str) -> Result<String> {
    use std::path::{Component, Path, PathBuf};
    ensure!(
        bounded(value, 4096) && bounded(cwd, 4096) && Path::new(cwd).is_absolute(),
        "path observation"
    );
    let joined = if Path::new(value).is_absolute() {
        PathBuf::from(value)
    } else {
        Path::new(cwd).join(value)
    };
    let mut output = PathBuf::new();
    for part in joined.components() {
        match part {
            Component::RootDir => output.push("/"),
            Component::Normal(v) => output.push(v),
            Component::CurDir => {}
            Component::ParentDir => {
                output.pop();
            }
            _ => anyhow::bail!("unsupported path"),
        }
    }
    Ok(output
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("path text"))?
        .to_owned())
}
fn root(
    option: &Option<String>,
    environment: &Option<String>,
    default: &Option<String>,
    cwd: &str,
) -> Result<String> {
    let value = option
        .as_deref()
        .or(environment.as_deref())
        .map(trim)
        .filter(|s| !s.is_empty())
        .or_else(|| default.as_deref().map(trim).filter(|s| !s.is_empty()))
        .ok_or_else(|| anyhow::anyhow!("missing path observation"))?;
    path(value, cwd)
}
fn id(value: &str) -> bool {
    let stem = value.strip_prefix('@').unwrap_or(value);
    if value.len() > 128
        || value.ends_with('.')
        || !stem
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return false;
    }
    let first = stem.split('.').next().unwrap().to_ascii_uppercase();
    !matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(first.len() == 4
            && (first.starts_with("COM") || first.starts_with("LPT"))
            && matches!(first.as_bytes()[3], b'1'..=b'9'))
}

fn sorted(values: impl Iterator<Item = String>) -> Vec<String> {
    // Node22 reference collation facts for the closed portable ASCII identifier alphabet.
    const ORDER: &[u8] = b"_-.@0123456789abcdefghijklmnopqrstuvwxyz";
    let rank = |byte: u8| {
        ORDER
            .iter()
            .position(|b| *b == byte)
            .expect("validated identifier")
    };
    let mut values = values.collect::<Vec<_>>();
    values.sort_by(|a, b| {
        let primary = a
            .bytes()
            .map(|b| rank(b.to_ascii_lowercase()))
            .cmp(b.bytes().map(|b| rank(b.to_ascii_lowercase())));
        primary.then_with(|| {
            a.bytes()
                .map(|b| b.is_ascii_uppercase())
                .cmp(b.bytes().map(|b| b.is_ascii_uppercase()))
        })
    });
    values
}
fn git(git: Git) -> Result<Value> {
    let Git::Observed {
        root,
        branch,
        upstream,
        head,
        status,
    } = git
    else {
        anyhow::bail!("Git observation unavailable")
    };
    let clean_text = |value: Option<String>, max: usize| -> Result<Option<String>> {
        match value {
            None => Ok(None),
            Some(value) => {
                let value = trim(&value);
                ensure!(bounded(value, max), "Git observation text");
                Ok(Some(value.to_owned()).filter(|s| !s.is_empty()))
            }
        }
    };
    let root = clean_text(root, 4096)?;
    if root.is_none() {
        return Ok(
            json!({"available":false,"root":null,"branch":null,"upstream":null,"head":null,"clean":null,"statusEntries":0,"hints":["No git workspace was detected from the current directory."]}),
        );
    }
    let branch = clean_text(branch, 4096)?;
    let upstream = clean_text(upstream, 4096)?;
    let head = clean_text(head, 4096)?;
    let status = match status {
        Some(value) => {
            ensure!(value.len() <= 262144, "Git status bound");
            Some(value)
        }
        None => None,
    };
    let count = status
        .as_deref()
        .map(trim)
        .filter(|s| !s.is_empty())
        .map_or(0, |s| {
            s.split('\n')
                .filter(|line| !line.strip_suffix('\r').unwrap_or(line).is_empty())
                .count()
        });
    ensure!(count <= 4096, "Git status rows");
    let mut hints = Vec::new();
    if count > 0 {
        hints.push("Git workspace has uncommitted or untracked changes.");
    }
    if upstream.is_none() {
        hints.push("Current branch has no upstream tracking branch.");
    }
    Ok(
        json!({"available":true,"root":root,"branch":branch,"upstream":upstream,"head":head,"clean":count==0,"statusEntries":count,"hints":hints}),
    )
}
fn blocker(gate: &str, id: &str, message: String, next: &str, service: Option<&str>) -> Value {
    let mut value = json!({"gate":gate,"id":id});
    if let Some(service) = service {
        value["serviceId"] = json!(service);
    }
    value["message"] = json!(message);
    value["nextAction"] = json!(next);
    value
}
pub fn project(args: &Args, frame: Frame) -> Result<Value> {
    let services_root = root(
        &args.services,
        &frame.services_root_environment,
        &frame.default_services_root,
        &frame.cwd,
    )?;
    let workspace_root = root(
        &args.workspace,
        &frame.workspace_root_environment,
        &frame.default_workspace_root,
        &frame.cwd,
    )?;
    let clock = chrono::DateTime::parse_from_rfc3339(&frame.generated_at)?;
    ensure!(
        frame.generated_at.len() == 24
            && clock.timestamp_subsec_nanos() < 1_000_000_000
            && clock
                .with_timezone(&chrono::Utc)
                .format("%Y-%m-%dT%H:%M:%S%.3fZ")
                .to_string()
                == frame.generated_at,
        "clock observation"
    );
    let git = git(frame.git)?;
    let mut blockers = Vec::new();
    let mut warnings = Vec::new();
    if git["clean"] == false {
        warnings.push(blocker(
            "workspace.git",
            "git_dirty",
            "Git workspace has uncommitted or untracked changes.".into(),
            "Commit, stash, or intentionally ignore the local changes before release automation.",
            None,
        ));
    }
    let services = match frame.discovery {
        Discovery::Unavailable => anyhow::bail!("source observation unavailable"),
        Discovery::Present { services } => services,
        Discovery::Missing => {
            blockers.push(blocker("runtime.servicesRoot","services_root_missing",format!("Configured servicesRoot does not exist: {services_root}"),"Create the services root or pass --services-root to the intended Service Lasso services directory.",None));
            vec![]
        }
        Discovery::Failed { message } => {
            ensure!(bounded(&message, 4096), "discovery failure text");
            blockers.push(blocker(
                "runtime.manifests",
                "manifest_discovery_failed",
                message,
                "Fix the service manifest error and rerun the readiness gate.",
                None,
            ));
            vec![]
        }
    };
    ensure!(services.len() <= MAX_SERVICES, "service bound");
    let mut seen = HashSet::new();
    let mut dependency_count = 0usize;
    for service in &services {
        dependency_count = dependency_count
            .checked_add(service.dependencies.len())
            .ok_or_else(|| anyhow::anyhow!("dependency count"))?;
        ensure!(dependency_count <= 65536, "dependency observation bound");
        ensure!(
            id(&service.id)
                && seen.insert(service.id.as_str())
                && service.dependencies.len() <= 256
                && service.dependencies.iter().all(|v| id(v)),
            "service observation"
        );
    }
    let enabled = services.iter().filter(|s| s.enabled).count();
    let disabled = services.len() - enabled;
    if enabled == 0 && blockers.is_empty() {
        blockers.push(blocker("baseline.services","no_enabled_services","No enabled services were discovered for baseline start.".into(),"Enable at least one baseline service or point --services-root at a populated service directory.",None));
    }
    if disabled > 0 {
        warnings.push(blocker("baseline.services","disabled_services_present",format!("{disabled} disabled service(s) were discovered and will not be included in baseline start."),"Review disabled service manifests if baseline coverage looks incomplete.",None));
    }
    let by_id = services
        .iter()
        .map(|s| (s.id.as_str(), s))
        .collect::<HashMap<_, _>>();
    let mut required = HashSet::new();
    for service in services.iter().filter(|s| s.enabled) {
        for dependency in &service.dependencies {
            if by_id.get(dependency.as_str()).is_none_or(|s| s.provider) {
                ensure!(
                    required.len() < 4096 || required.contains(dependency),
                    "provider requirement bound"
                );
                required.insert(dependency.clone());
            }
        }
    }
    let required = sorted(required.into_iter());
    let present = sorted(services.iter().filter(|s| s.provider).map(|s| s.id.clone()));
    let missing = required
        .iter()
        .filter(|s| !by_id.contains_key(s.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    for provider in &missing {
        blockers.push(blocker(
            "providers",
            "required_provider_missing",
            format!("Required provider manifest is missing: {provider}"),
            "Restore or import the missing provider manifest before baseline start.",
            Some(provider),
        ));
    }
    let ok = blockers.is_empty();
    let baseline = if !ok {
        "blocked"
    } else if disabled > 0 {
        "partial"
    } else {
        "ready"
    };
    let status = if !ok {
        "blocked"
    } else if !warnings.is_empty() {
        "partial"
    } else {
        "ready"
    };
    let next = blockers
        .first()
        .or_else(|| warnings.first())
        .and_then(|v| v["nextAction"].as_str())
        .unwrap_or(NEXT_READY);
    Ok(
        json!({"action":"gate","generatedAt":frame.generated_at,"ok":ok,"status":status,"servicesRoot":services_root,"workspaceRoot":workspace_root,
        "baseline":{"startPossible":ok,"status":baseline,"totalServices":services.len(),"enabledServices":enabled,"disabledServices":disabled,"blockers":blockers},
        "providers":{"status":if missing.is_empty(){"ready"}else{"blocked"},"required":required,"present":present,"missing":missing},
        "workspace":{"git":git},"blockers":blockers,"warnings":warnings,"nextAction":next}),
    )
}
pub fn render(value: &Value, json_output: bool) -> Result<Vec<u8>> {
    let mut output = if json_output {
        serde_json::to_string_pretty(value)?
    } else {
        let field = |v: &Value| match v {
            Value::String(s) => s.clone(),
            _ => v.to_string(),
        };
        let mut lines = vec![
            "[service-lasso] readiness gate".into(),
            format!("- status: {}", field(&value["status"])),
            format!(
                "- baselineStartPossible: {}",
                value["baseline"]["startPossible"]
            ),
            format!(
                "- services: enabled={} total={}",
                value["baseline"]["enabledServices"], value["baseline"]["totalServices"]
            ),
            format!(
                "- providers: required={} missing={}",
                value["providers"]["required"].as_array().unwrap().len(),
                value["providers"]["missing"].as_array().unwrap().len()
            ),
            format!(
                "- git: {} clean={}",
                value["workspace"]["git"]["branch"]
                    .as_str()
                    .unwrap_or("unknown"),
                value["workspace"]["git"]["clean"]
            ),
        ];
        for (key, label) in [("blockers", "blocked"), ("warnings", "warning")] {
            for row in value[key].as_array().unwrap() {
                lines.push(format!("- {label}: {}", row["message"].as_str().unwrap()));
            }
        }
        lines.push(format!(
            "- nextAction: {}",
            value["nextAction"].as_str().unwrap()
        ));
        lines.join("\n")
    };
    output.push('\n');
    ensure!(output.len() <= 1024 * 1024, "readiness output bound");
    Ok(output.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(words: &[&str]) -> Args {
        parse(&words.iter().map(|s| (*s).into()).collect::<Vec<_>>()).unwrap()
    }
    fn frame(services: Value) -> Value {
        json!({"cwd":"/generated/cwd","defaultServicesRoot":"/packaged/services","defaultWorkspaceRoot":"/packaged/workspace",
            "servicesRootEnvironment":"/observed/catalog","workspaceRootEnvironment":"/observed/work",
            "generatedAt":"2026-12-27T00:00:00.000Z","discovery":{"kind":"present","services":services},
            "git":{"kind":"observed","root":null,"branch":null,"upstream":null,"head":null,"status":null}})
    }
    fn service(id: &str, enabled: bool, provider: bool, deps: &[&str]) -> Value {
        json!({"id":id,"enabled":enabled,"provider":provider,"dependencies":deps})
    }
    fn report(value: Value) -> Result<Value> {
        project(
            &args(&["readiness", "gate"]),
            serde_json::from_value(value)?,
        )
    }
    #[test]
    fn providers_include_disabled_manifests_but_only_enabled_services_require_them() {
        let value = report(frame(json!([
            service("app", true, false, &["@java", "@node"]),
            service("@java", true, true, &[]),
            service("@node", false, true, &["absent"])
        ])))
        .unwrap();
        assert_eq!(value["ok"], true);
        assert_eq!(value["status"], "partial");
        assert_eq!(value["baseline"]["status"], "partial");
        assert_eq!(value["providers"]["required"], json!(["@java", "@node"]));
        assert_eq!(value["providers"]["present"], json!(["@java", "@node"]));
        assert_eq!(value["providers"]["missing"], json!([]));
        assert_eq!(value["warnings"][0]["id"], "disabled_services_present");
    }
    #[test]
    fn blockers_keep_provider_order_and_precede_git_warning_next_action() {
        let mut input = frame(json!([service(
            "app",
            true,
            false,
            &["a-a", "a_a", "@java"]
        )]));
        input["git"] = json!({"kind":"observed","root":"/generated/git","branch":"topic","upstream":null,"head":"abcdef0","status":"?? file\n"});
        let value = report(input).unwrap();
        assert_eq!(value["ok"], false);
        assert_eq!(
            value["providers"]["missing"],
            json!(["@java", "a_a", "a-a"])
        );
        assert_eq!(value["blockers"][0]["serviceId"], "@java");
        assert_eq!(value["warnings"][0]["id"], "git_dirty");
        assert_eq!(
            value["nextAction"],
            "Restore or import the missing provider manifest before baseline start."
        );
    }
    #[test]
    fn missing_sources_never_become_ready_and_unknown_observations_refuse() {
        let empty = report(frame(json!([]))).unwrap();
        assert_eq!(empty["blockers"][0]["id"], "no_enabled_services");
        let mut missing = frame(json!([]));
        missing["discovery"] = json!({"kind":"missing"});
        let value = report(missing).unwrap();
        assert_eq!(value["blockers"].as_array().unwrap().len(), 1);
        assert_eq!(value["blockers"][0]["id"], "services_root_missing");
        for key in ["discovery", "git"] {
            let mut absent = frame(json!([]));
            absent[key] = json!({"kind":"unavailable"});
            assert!(report(absent).is_err());
        }
        let mut absent = frame(json!([]));
        absent
            .as_object_mut()
            .unwrap()
            .remove("servicesRootEnvironment");
        assert!(report(absent).is_err());
    }
    #[test]
    fn explicit_paths_override_environment_but_blank_options_use_packaged_fallback() {
        let frame: Frame =
            serde_json::from_value(frame(json!([service("app", true, false, &[])]))).unwrap();
        let value = project(
            &args(&[
                "readiness",
                "gate",
                "--services-root",
                "first",
                "--services-root",
                "--json",
                "--workspace-root",
                "\u{feff} ",
                "--json",
            ]),
            frame,
        )
        .unwrap();
        assert_eq!(value["servicesRoot"], "/generated/cwd/--json");
        assert_eq!(value["workspaceRoot"], "/packaged/workspace");
        let value = report(super::tests::frame(json!([service(
            "app",
            true,
            false,
            &[]
        )])))
        .unwrap();
        assert_eq!(value["servicesRoot"], "/observed/catalog");
        for words in [
            vec![],
            vec!["readiness"],
            vec!["readiness", "gate", "--"],
            vec!["readiness", "gate", "--json=true"],
            vec!["readiness", "gate", "--services-root"],
            vec!["readiness", "gate", "extra"],
        ] {
            assert!(parse(&words.into_iter().map(String::from).collect::<Vec<_>>()).is_err());
        }
    }
    #[test]
    fn arrays_clocks_and_duplicate_identities_are_bounded_before_projection() {
        let mut input = frame(json!([
            service("app", true, false, &[]),
            service("app", true, false, &[])
        ]));
        assert!(report(input.clone()).is_err());
        input["discovery"]["services"] = json!(vec![service("app", true, false, &[]); 4097]);
        assert!(serde_json::from_value::<Frame>(input).is_err());
        let mut input = frame(json!([service("app", true, false, &[])]));
        input["discovery"]["services"][0]["dependencies"] = json!(vec!["app"; 257]);
        assert!(serde_json::from_value::<Frame>(input).is_err());
        for clock in [
            "2016-12-31T23:59:60.000Z",
            "2026-12-27t00:00:00.000Z",
            "not-a-date",
        ] {
            let mut input = frame(json!([]));
            input["generatedAt"] = json!(clock);
            assert!(report(input).is_err());
        }
    }
}

#[cfg(test)]
mod collation_tests {
    #[test]
    fn ascii_primary_weights_precede_whole_identifier_case_tiebreak() {
        let actual = super::sorted(
            ["aB", "Ab", "a-b", "A-b", "@1", "1a", "a.b", "a_b", "ab"]
                .into_iter()
                .map(String::from),
        );
        assert_eq!(
            actual,
            ["@1", "1a", "a_b", "a-b", "A-b", "a.b", "ab", "aB", "Ab"]
        );
        for bad in ["CON", "@com1.bin", "a.", "a/b", "é", ""] {
            assert!(!super::id(bad));
        }
    }
}
