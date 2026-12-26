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
struct Options {
    workspace: PathBuf,
    services: PathBuf,
    json: bool,
    generation: Option<String>,
}
fn options(args: &[String], mode: &str) -> Result<Options> {
    let (mut workspace, mut services, mut generation) = (None, None, None);
    let mut json = false;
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
        generation,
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
    if !options.workspace.exists() {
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
fn stop(options: &Options) -> Result<Value> {
    match probe(options, true)? {
        Selection::Stopped(record) => Ok(result(
            options,
            "already_stopped",
            record.as_ref(),
            vec![],
            true,
        )),
        Selection::Active {
            record,
            mut channel,
            ..
        } => {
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
            channel.shutdown()?;
            drop(channel);
            let deadline = Instant::now() + Duration::from_secs(30);
            while Instant::now() < deadline {
                if lasso_state::read_native_instance(&options.workspace)?
                    .as_ref()
                    .is_some_and(|current| current != &record)
                {
                    return Err("native instance changed during shutdown".into());
                }
                if lasso_state::native_lease_available(&options.workspace)?
                    && lasso_native::runtime::native_bound_stopped(
                        &options.workspace,
                        &options.services,
                        &record,
                    )?
                {
                    let address = record.api.strip_prefix("http://").unwrap().parse().unwrap();
                    if std::net::TcpStream::connect_timeout(&address, Duration::from_millis(200))
                        .is_err()
                    {
                        return Ok(result(options, "stopped", Some(&record), stopped, true));
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err("native shutdown closure unconfirmed".into())
        }
    }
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
    let (value, status) = match stop(&options) {
        Ok(value) => (value, ExitCode::SUCCESS),
        Err(_) => (
            result(&options, "blocked", None, vec![], false),
            ExitCode::FAILURE,
        ),
    };
    if options.json {
        println!("{}", serde_json::to_string_pretty(&value)?)
    } else {
        println!(
            "[service-lasso] workspace stop {}\n- ok: {}\n- workspaceRoot: {}\n- servicesRoot: {}\n- ownership: {}\n- health: {}",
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
    Ok(status)
}
