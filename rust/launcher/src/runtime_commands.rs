//! Local native discovery and lifecycle use authenticated, bound owner requests.
use crate::{checked_root, native_socket::Verified, root};
use lasso_catalog::Result;
use lasso_state::NativeInstance;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    process::ExitCode,
    time::{Duration, Instant},
};
struct StopFailure {
    phase: &'static str,
}
impl std::fmt::Display for StopFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "native stop failed at {}", self.phase)
    }
}
impl std::fmt::Debug for StopFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}
impl std::error::Error for StopFailure {}
fn stop_at<T>(phase: &'static str, result: Result<T>) -> Result<T> {
    result.map_err(|_| Box::new(StopFailure { phase }) as _)
}
fn stop_phase(error: &(dyn std::error::Error + 'static)) -> &'static str {
    error
        .downcast_ref::<StopFailure>()
        .map_or("unknown", |failure| failure.phase)
}
struct LaunchFailure {
    phase: &'static str,
    source: Box<dyn std::error::Error + Send + Sync>,
}
impl std::fmt::Display for LaunchFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "native launch failed at {}", self.phase)
    }
}
impl std::fmt::Debug for LaunchFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}
impl std::error::Error for LaunchFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.source.as_ref())
    }
}
pub(super) fn launch_at<T>(phase: &'static str, result: Result<T>) -> Result<T> {
    result.map_err(|source| Box::new(LaunchFailure { phase, source }) as _)
}
fn command_custody_contention(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut next = Some(error);
    let (mut acquisition, mut contended) = (false, false);
    while let Some(error) = next {
        acquisition |= error
            .downcast_ref::<LaunchFailure>()
            .is_some_and(|e| e.phase == "command-custody");
        contended |= error
            .downcast_ref::<lasso_state::Error>()
            .is_some_and(|e| match e {
                lasso_state::Error::Busy => true,
                lasso_state::Error::Io(io) => io.kind() == std::io::ErrorKind::AlreadyExists,
                _ => false,
            });
        next = error.source();
    }
    acquisition && contended
}
fn retry_start(
    error: &(dyn std::error::Error + 'static),
    emitted: bool,
    now: Instant,
    deadline: Instant,
) -> bool {
    !emitted && now < deadline && command_custody_contention(error)
}
fn launch_phase(error: &(dyn std::error::Error + 'static)) -> &'static str {
    let mut next = Some(error);
    let mut phase = "other";
    while let Some(error) = next {
        if let Some(failure) = error.downcast_ref::<LaunchFailure>() {
            phase = match failure.phase {
                "credential" | "owner-selection" | "active-services" | "components"
                | "owner-launch" | "ready-selection" | "ready-services" | "command-custody"
                | "gateway-spawn" | "component-identity" | "prior-retirement" => failure.phase,
                _ => "other",
            };
        }
        next = error.source();
    }
    phase
}
struct Options {
    workspace: PathBuf,
    services: PathBuf,
    json: bool,
    auto_approve: bool,
    generation: Option<String>,
    launch: Vec<String>,
}
fn options(args: &[String], mode: &str) -> Result<Options> {
    let (mut workspace, mut services, mut generation) = (None, None, None);
    let mut json = false;
    let mut launch = Vec::new();
    let mut port = false;
    let mut policy = false;
    let mut auto_approve = false;
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--workspace-root" if workspace.is_none() => {
                workspace = Some(words.next().ok_or("missing workspace root")?.clone())
            }
            "--services-root" if services.is_none() => {
                services = Some(words.next().ok_or("missing services root")?.clone())
            }
            "--json" if !json => json = true,
            "--port" if !port && matches!(mode, "start" | "restart") => {
                port = true;
                let value = words.next().ok_or("missing port")?;
                if value.is_empty()
                    || !value.bytes().all(|b| b.is_ascii_digit())
                    || value.parse::<u16>().ok().is_none_or(|n| n == 0)
                {
                    return Err("invalid port".into());
                }
                launch.extend([word.clone(), value.clone()]);
            }
            "--auto-approve" if !auto_approve && matches!(mode, "start" | "restart") => {
                auto_approve = true;
                launch.push(word.clone());
            }
            "--port-policy" if !policy && matches!(mode, "start" | "restart") => {
                policy = true;
                let value = words.next().ok_or("missing port policy")?;
                if !matches!(value.as_str(), "automatic" | "preferred" | "fixed") {
                    return Err("invalid port policy".into());
                }
                launch.extend([word.clone(), value.clone()]);
            }
            "--generation" if generation.is_none() && mode == "instance" => {
                let value = words.next().ok_or("missing generation")?;
                if value.is_empty()
                    || value.len() > 128
                    || !value.bytes().all(|b| b.is_ascii_graphic())
                {
                    return Err("invalid generation".into());
                }
                generation = Some(value.clone());
            }
            _ => return Err("unsupported native command option".into()),
        }
    }
    let workspace = match workspace {
        Some(value) => checked_root(value.into())?,
        None => root("SERVICE_LASSO_WORKSPACE_ROOT", "workspace")?,
    };
    let services = match services {
        Some(value) => checked_root(value.into())?,
        None => root("SERVICE_LASSO_SERVICES_ROOT", "services")?,
    };
    Ok(Options {
        workspace,
        services,
        json,
        auto_approve,
        generation,
        launch,
    })
}
fn credential(admin: bool) -> Result<(String, &'static str)> {
    let selected = if let Ok(token) = std::env::var("SERVICE_LASSO_API_TOKEN") {
        (token, "admin")
    } else if !admin {
        (
            std::env::var("LASSO_OBSERVER_TOKEN").map_err(|_| "native credential unavailable")?,
            "observer",
        )
    } else {
        return Err("native admin credential unavailable".into());
    };
    if !(32..=512).contains(&selected.0.len()) || !selected.0.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err("invalid native credential".into());
    }
    Ok(selected)
}
enum Selection {
    Stopped(Option<NativeInstance>),
    Active {
        record: NativeInstance,
        view: Value,
        channel: Box<Verified>,
    },
}
fn probe(options: &Options, admin: bool) -> Result<Selection> {
    if !options.workspace.exists() || std::fs::read_dir(&options.workspace)?.next().is_none() {
        return Ok(Selection::Stopped(None));
    }
    let record = lasso_state::read_native_instance(&options.workspace)?;
    if record.as_ref().is_some_and(|r| {
        lasso_state::native_catalog_id(&options.services)
            .ok()
            .as_ref()
            != Some(&r.services_id)
    }) {
        return Err("native catalog lane mismatch".into());
    }
    if lasso_state::native_lease_available(&options.workspace)? {
        if match &record {
            Some(record) => lasso_native::runtime::native_bound_stopped(
                &options.workspace,
                &options.services,
                record,
            )?,
            None => lasso_native::runtime::native_quiescent(&options.workspace, &options.services)?,
        } {
            return Ok(Selection::Stopped(record));
        }
        return Err("native terminal checkpoint unconfirmed".into());
    }
    let record = record.ok_or("native instance unavailable")?;
    if options
        .generation
        .as_ref()
        .is_some_and(|s| s != &record.instance_id)
    {
        return Err("native generation mismatch".into());
    }
    let (token, role) = credential(admin)?;
    let mut channel = Verified::connect(
        &options.workspace,
        &options.services,
        record.clone(),
        token,
        role,
    )?;
    let view = channel.get("/api/runtime/instance")?;
    let observed: NativeInstance = serde_json::from_value(view["nativeBinding"].clone())?;
    if observed != record
        || view["instance"]["instanceId"] != record.instance_id
        || view["instance"]["generationId"] != record.instance_id
        || view["instance"]["apiUrl"] != record.api
    {
        return Err("native owner readback mismatch".into());
    }
    Ok(Selection::Active {
        record,
        view,
        channel: Box::new(channel),
    })
}
fn empty_view(reason: &str, unknown: bool) -> Value {
    json!({"instance":null,"registry":{"path":null,"activeCount":0,"staleCount":0,"unknownCount":usize::from(unknown),"instances":[],"scope":"native-selected-workspace"},"generations":{"path":null,"activeGenerationId":null,"generations":[]},"selection":{"classification":if unknown{"unknown_owner"}else{"not_found"},"reason":reason,"selectedGenerationId":null,"selectedInstanceId":null,"candidateGenerationIds":[],"endpoint":null,"runtimeIdentity":null,"workspaceRoot":null,"servicesRoot":null},"provenance":{"scope":"native-selected-workspace","unavailable":["global-instance-registry","reference-generation-registry"]}})
}
fn print_instance(value: &Value, as_json: bool) -> Result<()> {
    if as_json {
        println!("{}", serde_json::to_string_pretty(value)?);
        return Ok(());
    }
    println!("[service-lasso] runtime instance");
    let instance = &value["instance"];
    if instance.is_null() {
        println!("- current: not recorded")
    } else {
        for (label, key) in [
            ("current", "instanceId"),
            ("generation", "generationId"),
            ("status", "status"),
            ("api", "apiUrl"),
            ("servicesRoot", "servicesRoot"),
            ("workspaceRoot", "workspaceRoot"),
        ] {
            println!("- {label}: {}", instance[key].as_str().unwrap_or("null"));
        }
    }
    println!(
        "- registry: null\n- active: {}\n- stale: {}\n- unknown: {}",
        value["registry"]["activeCount"],
        value["registry"]["staleCount"],
        value["registry"]["unknownCount"]
    );
    println!(
        "- selection: {} ({})",
        value["selection"]["classification"]
            .as_str()
            .unwrap_or("unknown_owner"),
        value["selection"]["reason"]
            .as_str()
            .unwrap_or("native_owner_unavailable")
    );
    Ok(())
}
fn result(
    options: &Options,
    outcome: &str,
    record: Option<&NativeInstance>,
    stopped: Vec<String>,
    ok: bool,
) -> Value {
    let api = record.map(|r| r.api.clone());
    let id = record.map(|r| r.instance_id.clone());
    let port = api
        .as_ref()
        .and_then(|s| s.rsplit_once(':'))
        .and_then(|(_, s)| s.parse::<u16>().ok());
    json!({"schema":"service-lasso.workspace-lifecycle.v1","action":"stop","outcome":outcome,"ok":ok,"status":if ok{"completed"}else{"blocked"},"workspaceRoot":options.workspace,"servicesRoot":options.services,"ownership":if ok{"not_running"}else{"unknown_owner"},"stopMode":if outcome=="stopped"{"online"}else{"none"},"apiReachable":false,"instanceId":id,"generationId":id,"ownerPid":null,"apiUrl":api,"apiPort":port,"stoppedServices":stopped,"startedServices":[],"endpoints":record.map(|r|vec![json!({"name":"api","url":r.api})]).unwrap_or_default(),"health":if ok{"stopped"}else{"unknown"},"blockers":if ok{vec![]}else{vec!["native_shutdown_unconfirmed"]},"logPaths":[],"requestedServiceIds":[],"serviceOrder":[],"services":[]})
}
struct StopReceipt {
    output: Value,
    binding: Option<NativeInstance>,
}
fn stop(options: &Options) -> Result<StopReceipt> {
    match stop_at("owner-selection", probe(options, true))? {
        Selection::Stopped(record) => Ok(StopReceipt {
            output: result(options, "already_stopped", record.as_ref(), vec![], true),
            binding: record,
        }),
        Selection::Active {
            record,
            mut channel,
            ..
        } => {
            let stopped = stop_at(
                "service-inventory",
                (|| -> Result<Vec<String>> {
                    let services = channel.get("/api/services")?;
                    let rows = services["services"]
                        .as_array()
                        .ok_or("invalid native services")?;
                    let mut stopped = Vec::new();
                    for row in rows {
                        if row["lifecycle"]["running"] == true {
                            stopped.push(
                                row["id"]
                                    .as_str()
                                    .ok_or("invalid native service identity")?
                                    .to_string(),
                            );
                        }
                    }
                    Ok(stopped)
                })(),
            )?;
            stop_at("shutdown-admission", channel.request_shutdown())?;
            drop(channel);
            let deadline = Instant::now() + Duration::from_secs(30);
            while Instant::now() < deadline {
                if stop_at(
                    "terminal-observation",
                    crate::native_socket::shutdown_progress(
                        &options.workspace,
                        &options.services,
                        &record,
                    ),
                )? {
                    let address = record.api.strip_prefix("http://").unwrap().parse().unwrap();
                    if std::net::TcpStream::connect_timeout(&address, Duration::from_millis(200))
                        .is_err()
                    {
                        return Ok(StopReceipt {
                            output: result(options, "stopped", Some(&record), stopped, true),
                            binding: Some(record),
                        });
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            stop_at(
                "terminal-timeout",
                Err("native shutdown closure unconfirmed".into()),
            )
        }
    }
}
fn prior_cleanup_complete(options: &Options, binding: Option<&NativeInstance>) -> Result<bool> {
    if let Some(record) = binding {
        if !crate::native_socket::retirement_progress(
            &options.workspace,
            &options.services,
            record,
        )? {
            return Ok(false);
        }
    } else if !options.workspace.exists() {
        return Ok(true);
    } else if lasso_state::read_native_instance(&options.workspace)?.is_some() {
        return Ok(false);
    }
    for name in ["workspace-command.lock", "workspace-command.lock.recovery"] {
        match std::fs::symlink_metadata(options.workspace.join(".service-lasso").join(name)) {
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(true)
}

fn print_lifecycle(options: &Options, value: &Value) -> Result<()> {
    if options.json {
        println!("{}", serde_json::to_string_pretty(&value)?)
    } else {
        println!(
            "[service-lasso] workspace {} {}\n- ok: {}\n- workspaceRoot: {}\n- servicesRoot: {}\n- ownership: {}\n- health: {}",
            value["action"].as_str().unwrap(),
            value["outcome"].as_str().unwrap(),
            value["ok"],
            options.workspace.display(),
            options.services.display(),
            value["ownership"].as_str().unwrap(),
            value["health"].as_str().unwrap()
        );
        if let Some(api) = value["apiUrl"].as_str() {
            println!("- api: {api}");
        }
    }
    Ok(())
}
fn live_result(
    options: &Options,
    action: &str,
    outcome: &str,
    record: &NativeInstance,
    view: &Value,
    rows: &Value,
    stopped: &[String],
) -> Result<Value> {
    let mut value = result(options, outcome, Some(record), stopped.to_vec(), true);
    let services = rows["services"]
        .as_array()
        .ok_or("invalid native service inventory")?;
    let mut started = Vec::new();
    for row in services {
        if row["lifecycle"]["running"] == true {
            started.push(
                row["id"]
                    .as_str()
                    .ok_or("invalid native service identity")?
                    .to_string(),
            );
        }
    }
    value["action"] = json!(action);
    value["ownership"] = json!("owned");
    value["apiReachable"] = json!(true);
    value["ownerPid"] = view["instance"]["pid"].clone();
    value["startedServices"] = json!(started);
    value["health"] = json!("healthy");
    Ok(value)
}
fn existing_owner_services(action: &str, read: impl FnOnce() -> Result<Value>) -> Result<Value> {
    if action != "start" {
        return Err("restart observed an intervening native owner".into());
    }
    read()
}
fn start_once(
    options: &Options,
    action: &str,
    stopped: &[String],
    emitted: &mut bool,
    resolved: &crate::runtime_launch::Resolved,
    components: Option<crate::components::Components>,
    stop_mode: &str,
) -> Result<ExitCode> {
    launch_at("credential", credential(true))?;
    match launch_at("owner-selection", probe(options, true))? {
        Selection::Active {
            record,
            view,
            mut channel,
        } => {
            let rows = launch_at(
                "active-services",
                existing_owner_services(action, || channel.get("/api/services")),
            )?;
            let mut value = live_result(
                options,
                action,
                "already_running",
                &record,
                &view,
                &rows,
                stopped,
            )?;
            value["stopMode"] = json!(stop_mode);
            print_lifecycle(options, &value)?;
            *emitted = true;
            return Ok(ExitCode::SUCCESS);
        }
        Selection::Stopped(Some(_)) => {
            return Err("native previous locator requires retained owner cleanup".into());
        }
        Selection::Stopped(None) => (),
    }
    let components = match components {
        Some(value) => value,
        None => launch_at("components", crate::components::Components::load())?,
    };
    launch_at(
        "owner-launch",
        crate::runtime_launch::run_resolved(resolved.clone(), components, true, &mut |expected| {
            let Selection::Active {
                record,
                view,
                mut channel,
            } = launch_at("ready-selection", probe(options, true))?
            else {
                return Err("native ready owner unavailable".into());
            };
            if &record != expected {
                return Err("native ready owner changed".into());
            }
            let rows = launch_at("ready-services", channel.get("/api/services"))?;
            let outcome = if action == "restart" {
                "restarted"
            } else {
                "started"
            };
            let mut value = live_result(options, action, outcome, &record, &view, &rows, stopped)?;
            value["stopMode"] = json!(stop_mode);
            print_lifecycle(options, &value)?;
            *emitted = true;
            Ok(())
        }),
    )
}
fn blocked(
    options: &Options,
    action: &str,
    stopped: Vec<String>,
    reason: &str,
    stop_mode: &str,
) -> Result<ExitCode> {
    let mut value = result(options, "blocked", None, stopped, false);
    value["action"] = json!(action);
    value["blockers"] = json!([reason]);
    value["stopMode"] = json!(stop_mode);
    print_lifecycle(options, &value)?;
    Ok(ExitCode::FAILURE)
}
fn start(
    options: &Options,
    action: &str,
    stopped: Vec<String>,
    resolved: crate::runtime_launch::Resolved,
    components: crate::components::Components,
    stop_mode: &str,
) -> Result<ExitCode> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut emitted = false;
    let mut components = Some(components);
    loop {
        match start_once(
            options,
            action,
            &stopped,
            &mut emitted,
            &resolved,
            components.take(),
            stop_mode,
        ) {
            Ok(status) => return Ok(status),
            Err(error) if retry_start(error.as_ref(), emitted, Instant::now(), deadline) => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(error) if emitted => return Err(error),
            Err(error) => {
                eprintln!(
                    "[service-lasso] native launch unconfirmed at {}",
                    launch_phase(error.as_ref())
                );
                return blocked(
                    options,
                    action,
                    stopped,
                    "runtime:launch_unconfirmed",
                    stop_mode,
                );
            }
        }
    }
}
fn launch_words(options: &Options) -> Result<Vec<String>> {
    let mut words = vec![
        "--workspace-root".into(),
        options
            .workspace
            .to_str()
            .ok_or("invalid workspace root")?
            .to_owned(),
        "--services-root".into(),
        options
            .services
            .to_str()
            .ok_or("invalid services root")?
            .to_owned(),
    ];
    words.extend(options.launch.clone());
    if options.auto_approve && !words.iter().any(|word| word == "--auto-approve") {
        words.push("--auto-approve".into());
    }
    Ok(words)
}
pub fn run(mode: &str, args: &[String]) -> Result<ExitCode> {
    let options = options(args, mode)?;
    if mode == "instance" {
        let view = match probe(&options, false) {
            Ok(Selection::Active { view, .. }) => view,
            Ok(Selection::Stopped(_)) => empty_view("native_owner_stopped", false),
            Err(_) => empty_view("native_owner_unavailable", true),
        };
        print_instance(&view, options.json)?;
        return Ok(ExitCode::SUCCESS);
    }
    let prepared = if matches!(mode, "start" | "restart") {
        match crate::runtime_launch::resolve(&launch_words(&options)?).and_then(|resolved| {
            let components = crate::runtime_launch::validate_profile(
                &resolved,
                crate::components::Components::load()?,
            )?;
            Ok((resolved, components))
        }) {
            Ok(value) => Some(value),
            Err(_) => {
                return blocked(
                    &options,
                    mode,
                    vec![],
                    "runtime:launch_preflight_refused",
                    "none",
                );
            }
        }
    } else {
        None
    };
    let operation = if mode == "start" {
        let (resolved, components) = prepared.unwrap();
        return start(&options, mode, vec![], resolved, components, "none");
    } else if mode == "restart" {
        let receipt = match stop(&options) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("native stop failed at {}", stop_phase(error.as_ref()));
                return blocked(
                    &options,
                    mode,
                    vec![],
                    "runtime:shutdown_unconfirmed",
                    "none",
                );
            }
        };
        let value = receipt.output;
        let stop_mode = value["stopMode"]
            .as_str()
            .ok_or("invalid stop mode")?
            .to_owned();
        let stopped = value["stoppedServices"]
            .as_array()
            .ok_or("invalid stopped inventory")?
            .iter()
            .map(|s| {
                s.as_str()
                    .map(str::to_owned)
                    .ok_or("invalid stopped identity")
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            match prior_cleanup_complete(&options, receipt.binding.as_ref()) {
                Ok(true) => break,
                Ok(false) => (),
                Err(_) => {
                    return blocked(
                        &options,
                        mode,
                        stopped,
                        "runtime:previous_owner_cleanup_unconfirmed",
                        &stop_mode,
                    );
                }
            }
            if Instant::now() >= until {
                return blocked(
                    &options,
                    mode,
                    stopped,
                    "runtime:previous_owner_cleanup_unconfirmed",
                    &stop_mode,
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let (resolved, components) = prepared.unwrap();
        return start(&options, mode, stopped, resolved, components, &stop_mode);
    } else {
        stop(&options).map(|receipt| receipt.output)
    };
    let (value, status) = match operation {
        Ok(value) => (value, ExitCode::SUCCESS),
        Err(error) => {
            eprintln!("native stop failed at {}", stop_phase(error.as_ref()));
            (
                result(&options, "blocked", None, vec![], false),
                ExitCode::FAILURE,
            )
        }
    };
    print_lifecycle(&options, &value)?;
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn words(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| s.to_string()).collect()
    }
    #[test]
    fn auto_approve_is_explicit_and_only_forwarded_when_passed() {
        let base = || Options {
            workspace: PathBuf::from("/tmp/trust-workspace"),
            services: PathBuf::from("/tmp/trust-services"),
            json: false,
            auto_approve: false,
            generation: None,
            launch: vec![],
        };
        let default_words = launch_words(&base()).unwrap();
        assert!(!default_words.iter().any(|word| word == "--auto-approve"));

        let approved = options(&words(&["--auto-approve"]), "start").unwrap();
        assert!(approved.auto_approve);
        let explicit_words = launch_words(&approved).unwrap();
        assert!(explicit_words.iter().any(|word| word == "--auto-approve"));
        assert_eq!(
            explicit_words
                .iter()
                .filter(|word| *word == "--auto-approve")
                .count(),
            1
        );

        let explicit = Options {
            auto_approve: true,
            ..base()
        };
        assert!(
            launch_words(&explicit)
                .unwrap()
                .iter()
                .any(|word| word == "--auto-approve")
        );
    }
    #[test]
    fn stop_diagnostics_do_not_expose_source_errors() {
        let error =
            stop_at::<()>("shutdown-admission", Err("PRIVATE-CREDENTIAL-PATH".into())).unwrap_err();
        assert_eq!(stop_phase(error.as_ref()), "shutdown-admission");
        assert!(!format!("{error} {error:?}").contains("PRIVATE"));
    }
    #[test]
    fn launch_diagnostics_never_format_private_source_errors() {
        let error =
            launch_at::<()>("owner-selection", Err("PRIVATE-CREDENTIAL-PATH".into())).unwrap_err();
        assert_eq!(launch_phase(error.as_ref()), "owner-selection");
        assert!(!format!("{error} {error:?}").contains("PRIVATE"));
        let error = launch_at::<()>("owner-launch", Err(error)).unwrap_err();
        assert_eq!(launch_phase(error.as_ref()), "owner-selection");
    }
    #[test]
    fn only_typed_pre_spawn_custody_contention_is_newly_retryable() {
        for phase in [
            "command-custody",
            "owner-selection",
            "gateway-spawn",
            "prior-retirement",
        ] {
            for contended in [true, false] {
                let source: Box<dyn std::error::Error + Send + Sync> = if contended {
                    lasso_state::Error::Busy.into()
                } else {
                    lasso_state::Error::UnsafePath.into()
                };
                let error = launch_at::<()>(phase, Err(source)).unwrap_err();
                assert_eq!(
                    command_custody_contention(error.as_ref()),
                    phase == "command-custody" && contended
                );
            }
        }
        let error = launch_at::<()>(
            "command-custody",
            Err(
                lasso_state::Error::Io(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
                    .into(),
            ),
        )
        .unwrap_err();
        assert!(command_custody_contention(error.as_ref()));
        let error = launch_at::<()>("command-custody", Err("Busy AlreadyExists PRIVATE".into()))
            .unwrap_err();
        assert!(!command_custody_contention(error.as_ref()));
    }
    #[test]
    fn command_name_cannot_authorize_later_phase_retry_or_extend_budget() {
        let root = crate::owned_test_root();
        let name = root.path().join("workspace-command.lock");
        std::fs::write(&name, b"foreign command evidence").unwrap();
        let now = Instant::now();
        let deadline = now + Duration::from_secs(3);
        for phase in [
            "owner-launch",
            "gateway-spawn",
            "ready-selection",
            "ready-services",
            "prior-retirement",
        ] {
            let error = launch_at::<()>(phase, Err(lasso_state::Error::Busy.into())).unwrap_err();
            assert!(!retry_start(error.as_ref(), false, now, deadline));
        }
        let error =
            launch_at::<()>("command-custody", Err(lasso_state::Error::Busy.into())).unwrap_err();
        assert!(retry_start(error.as_ref(), false, now, deadline));
        assert!(!retry_start(error.as_ref(), true, now, deadline));
        assert!(!retry_start(error.as_ref(), false, deadline, deadline));
        assert_eq!(std::fs::read(name).unwrap(), b"foreign command evidence");
    }
    #[test]
    fn retired_names_do_not_complete_cleanup_until_captured_lease_is_released() {
        let root = crate::owned_test_root();
        let workspace = root.path().join("workspace");
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        let services = root.path().join("services");
        std::fs::create_dir(&services).unwrap();
        let mut runtime = lasso_native::runtime::Runtime::open(
            &workspace,
            &services,
            &std::env::current_exe().unwrap(),
        )
        .unwrap();
        let record = runtime
            .publish_instance(
                &format!("native-owner-{}", "d".repeat(32)),
                "http://127.0.0.1:12345",
            )
            .unwrap();
        runtime.shutdown().unwrap();
        drop(runtime);
        let options = Options {
            workspace: workspace.clone(),
            services,
            json: true,
            auto_approve: false,
            generation: None,
            launch: vec![],
        };
        assert!(!prior_cleanup_complete(&options, Some(&record)).unwrap());
        let retiring =
            lasso_state::Workspace::open_bound(&workspace, &record.workspace_id).unwrap();
        retiring.retire_native_instance(&record).unwrap();
        assert!(
            lasso_state::read_native_instance(&workspace)
                .unwrap()
                .is_none()
        );
        assert!(
            !workspace
                .join(".service-lasso/workspace-command.lock")
                .exists()
        );
        // The previous names-only condition passes here, but its lease is still held.
        assert!(!prior_cleanup_complete(&options, Some(&record)).unwrap());
        let mut successor = record.clone();
        successor.instance_id = format!("native-owner-{}", "c".repeat(32));
        retiring.publish_native_instance(&successor).unwrap();
        assert!(prior_cleanup_complete(&options, Some(&record)).is_err());
        retiring.retire_native_instance(&successor).unwrap();
        drop(retiring);
        assert!(prior_cleanup_complete(&options, Some(&record)).unwrap());
        let recovery = workspace.join(".service-lasso/workspace-command.lock.recovery");
        std::fs::write(&recovery, b"foreign evidence").unwrap();
        assert!(!prior_cleanup_complete(&options, Some(&record)).unwrap());
        assert_eq!(std::fs::read(&recovery).unwrap(), b"foreign evidence");
        std::fs::remove_file(&recovery).unwrap();
        std::fs::rename(&workspace, root.path().join("original")).unwrap();
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        assert!(prior_cleanup_complete(&options, Some(&record)).is_err());
    }
    #[test]
    fn restart_rejects_intervening_owner_before_reading_its_services() {
        for action in ["restart", "unknown"] {
            let reads = std::cell::Cell::new(0);
            let result = existing_owner_services(action, || {
                reads.set(reads.get() + 1);
                Ok(json!({"services":[]}))
            });
            assert!(result.is_err());
            assert_eq!(reads.get(), 0);
        }
        let reads = std::cell::Cell::new(0);
        let result = existing_owner_services("start", || {
            reads.set(reads.get() + 1);
            Ok(json!({"services":[]}))
        })
        .unwrap();
        assert_eq!(reads.get(), 1);
        assert_eq!(result, json!({"services":[]}));
    }
    #[test]
    fn lifecycle_options_are_closed_before_runtime_admission() {
        for mode in ["start", "restart"] {
            for args in [
                vec!["--port", "0"],
                vec!["--port", "65536"],
                vec!["--port", "-1"],
                vec!["--port-policy", "unknown"],
                vec!["--port", "12345", "--port", "12346"],
                vec!["--json", "--json"],
                vec!["--noautostart"],
                vec!["--generation", "foreign"],
                vec!["--unknown"],
            ] {
                assert!(options(&words(&args), mode).is_err(), "{mode}: {args:?}");
            }
            let parsed = options(
                &words(&["--port", "12345", "--port-policy", "fixed", "--json"]),
                mode,
            )
            .unwrap();
            assert!(options(&words(&["--port-policy", "fixed"]), mode).is_ok());
            assert!(parsed.json);
            assert!(!parsed.auto_approve);
            assert_eq!(
                parsed.launch,
                words(&["--port", "12345", "--port-policy", "fixed"])
            );
            let approved = options(&words(&["--auto-approve"]), mode).unwrap();
            assert!(approved.auto_approve);
            assert_eq!(approved.launch, words(&["--auto-approve"]));
            assert!(options(&words(&["--auto-approve", "--auto-approve"]), mode).is_err());
        }
        assert!(options(&words(&["--port", "12345"]), "stop").is_err());
        assert!(options(&words(&["--port", "12345"]), "instance").is_err());
        assert!(options(&words(&["--auto-approve"]), "stop").is_err());
        assert!(options(&words(&["--auto-approve"]), "instance").is_err());
    }
}
