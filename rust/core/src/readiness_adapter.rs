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
    default_services_root: Option<String>,
    default_workspace_root: Option<String>,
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
        root: Option<String>,
        branch: Option<String>,
        upstream: Option<String>,
        head: Option<String>,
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
fn root(option: &Option<String>, default: &Option<String>, cwd: &str) -> Result<String> {
    let value = option
        .as_deref()
        .map(trim)
        .filter(|s| !s.is_empty())
        .or_else(|| default.as_deref().map(trim).filter(|s| !s.is_empty()))
        .ok_or_else(|| anyhow::anyhow!("missing path observation"))?;
    path(value, cwd)
}
fn id(value: &str) -> bool {
    value.len() <= 128 && {
        let stem = value.strip_prefix('@').unwrap_or(value);
        stem.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && stem
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    }
}
fn sorted(values: impl Iterator<Item = String>) -> Vec<String> {
    // Node22 reference collation facts for this closed lowercase ASCII identifier subset.
    const ORDER: &[u8] = b"_-@0123456789abcdefghijklmnopqrstuvwxyz";
    let rank = |byte: u8| {
        ORDER
            .iter()
            .position(|b| *b == byte)
            .expect("validated identifier")
    };
    let mut values = values.collect::<Vec<_>>();
    values.sort_by(|a, b| a.bytes().map(rank).cmp(b.bytes().map(rank)));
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
    let services_root = root(&args.services, &frame.default_services_root, &frame.cwd)?;
    let workspace_root = root(&args.workspace, &frame.default_workspace_root, &frame.cwd)?;
    ensure!(
        frame.generated_at.len() == 24
            && frame.generated_at.ends_with('Z')
            && chrono::DateTime::parse_from_rfc3339(&frame.generated_at).is_ok(),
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
    for service in &services {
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
