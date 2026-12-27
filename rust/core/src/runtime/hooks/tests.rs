use super::*;
use std::process::Command;

#[test]
#[ignore = "paired native custodian and compiled reference required"]
fn paired_hooks() -> Result<()> {
    let root = tempfile::tempdir()?.keep();
    let bin = PathBuf::from(std::env::var_os("LASSO_HOOK_BIN").context("fixture bin")?);
    let custodian = bin.join("lasso-process-custodian");
    let exe = root.join("hookfixture");
    let src = root.join("fixture.rs");
    fs::write(
        &src,
        r#"
 use std::{io::Write,env,fs::OpenOptions};
 fn main(){
 let phase=env::var("SERVICE_HOOK_PHASE").unwrap();
 assert_eq!(env::var("SERVICE_ID").unwrap(),"demo");
 assert_eq!(env::current_dir().unwrap(),std::path::PathBuf::from(env::var("SERVICE_ROOT").unwrap()));
 assert_eq!(env::var("HOOK_MARKER").unwrap(),"check");
 let mode=env::args().nth(1).unwrap();
 let mut file=OpenOptions::new().append(true).create(true).open("effects").unwrap();
 writeln!(file,"{phase}:{mode}").unwrap();
 file.sync_all().unwrap();
 if mode=="drift" {
    OpenOptions::new().append(true).open("otherfixture").unwrap().write_all(b"changed").unwrap();
 }
 println!("PRIVATE_HOOK_OUTPUT");
 match mode.as_str(){"wait"=>std::thread::sleep(std::time::Duration::from_secs(10)),"fail"=>std::process::exit(7),_=>{}}
 }
 "#,
    )?;
    ensure!(
        Command::new("rustc")
            .arg(&src)
            .arg("-o")
            .arg(&exe)
            .status()?
            .success(),
        "fixture compile failed"
    );
    let node = Path::new(env!("CARGO_MANIFEST_DIR")).join("../acceptance/hook-phase.mjs");
    paired_update_sequences(&root, &custodian, &exe, &node)?;
    for (phase, mode, policy) in [
        ("preRestart", "pass", None),
        ("postRestart", "fail", None),
        ("preUpgrade", "fail", Some("warn")),
        ("postUpgrade", "fail", Some("continue")),
        ("rollback", "wait", Some("block")),
        ("onFailure", "pass", Some("block")),
    ] {
        let base = root.join(phase);
        let catalog = base.join("catalog");
        let service = catalog.join("demo");
        let reference = base.join("reference");
        let step = |arg: &str| json!({"name":arg,"command":exe,"args":[arg],"env":{"HOOK_MARKER":"check"},"timeoutSeconds":1});
        let mut first = step(mode);
        if let Some(p) = policy {
            first["failurePolicy"] = json!(p);
        }
        let other = service.join("otherfixture");
        let mut manifest = json!({"id":"demo","name":"demo","executable":exe,"hooks":{(phase):[first,step("next")]}});
        if phase == "preRestart" {
            let mut next = step("next");
            next["command"] = json!(other);
            manifest["hooks"]["rollback"] = json!([step("drift"), next]);
        }
        for dir in [&service, &reference] {
            fs::create_dir_all(dir)?;
            fs::write(dir.join("service.json"), serde_json::to_vec(&manifest)?)?;
        }
        fs::copy(&exe, &other)?;
        drop(lasso_state::create_private_workspace(
            base.join("workspace"),
        )?);
        let mut rt = Runtime::open(&base.join("workspace"), &catalog, &custodian)?;
        let binding = rt.hook_binding("demo", phase)?;
        assert!(rt.trial_phase("demo", phase, "wrong").is_err());
        assert!(!service.join("effects").exists());
        let outcome = rt.trial_phase("demo", phase, &binding)?;
        let old = Command::new("node")
            .arg(&node)
            .arg(&reference)
            .arg(phase)
            .output()?;
        ensure!(
            old.status.success(),
            "previous phase failed: {}",
            String::from_utf8_lossy(&old.stderr)
        );
        assert_eq!(
            outcome,
            serde_json::from_slice::<V>(&old.stdout)?,
            "{phase}"
        );
        let effects = fs::read(service.join("effects"))?;
        assert_eq!(effects, fs::read(reference.join("effects"))?);
        assert!(rt.hook_binding("demo", "unknown").is_err());
        if phase == "preRestart" {
            let reference_program = reference.join("otherfixture");
            fs::copy(&exe, &reference_program)?;
            manifest["hooks"]["rollback"][1]["command"] = json!(reference_program);
            fs::write(
                reference.join("service.json"),
                serde_json::to_vec(&manifest)?,
            )?;
            let refusal = Command::new("node")
                .arg(&node)
                .arg(&reference)
                .arg("rollback")
                .output()?;
            assert!(!refusal.status.success());
            assert!(
                String::from_utf8_lossy(&refusal.stderr)
                    .contains("rollback:1\" executable inputs changed after guarded preflight")
            );
            let old = rt.hook_binding("demo", "rollback")?;
            assert!(rt.trial_phase("demo", "rollback", &old).is_err());
            let mut expected = effects.clone();
            expected.extend_from_slice(b"rollback:drift\n");
            assert_eq!(fs::read(service.join("effects"))?, expected);
            assert_eq!(fs::read(reference.join("effects"))?, expected);
            assert_ne!(old, rt.hook_binding("demo", "rollback")?);
        }
        if phase == "onFailure" {
            use std::io::Write;
            fs::OpenOptions::new()
                .append(true)
                .open(&exe)?
                .write_all(b"changed")?;
            assert_ne!(binding, rt.hook_binding("demo", phase)?);
            assert!(rt.trial_phase("demo", phase, &binding).is_err());
            assert_eq!(effects, fs::read(service.join("effects"))?);
        }
    }
    fs::remove_dir_all(root)?;
    Ok(())
}

fn paired_update_sequences(root: &Path, custodian: &Path, exe: &Path, node: &Path) -> Result<()> {
    use Phase::*;
    use update_hooks::{Inputs, Outcome, Phase, Plan, Step};
    fn observe(rt: &Runtime) -> Result<Inputs> {
        Inputs::capture(|phase| {
            let hooks = rt.inventory.services["demo"]
                .get("hooks")
                .context("fixture hooks")?;
            if hooks.get(phase.name()).is_none() {
                return Ok(None);
            }
            rt.hook_binding("demo", phase.name()).map(Some)
        })
    }
    for (name, blocked, extraction_failed, expected) in [
        ("normal", vec![], false, vec![Pre, Post]),
        ("pre", vec![Pre], false, vec![Pre, Rollback, Failure]),
        (
            "post",
            vec![Post],
            false,
            vec![Pre, Post, Rollback, Failure],
        ),
        (
            "rollback",
            vec![Rollback],
            true,
            vec![Pre, Rollback, Failure],
        ),
        ("empty", vec![], false, vec![]),
        ("drift", vec![], false, vec![Pre]),
    ] {
        let base = root.join(format!("update-{name}"));
        let catalog = base.join("catalog");
        let service = catalog.join("demo");
        let reference = base.join("reference");
        let mut manifest = json!({"id":"demo","name":"Demo","executable":exe,"hooks":{}});
        let other = base.join("postfixture");
        fs::create_dir_all(&base)?;
        fs::copy(exe, &other)?;
        if name != "empty" {
            for phase in Phase::ORDER {
                let program = if phase == Post { &other } else { exe };
                let arg = if blocked.contains(&phase) {
                    "fail"
                } else {
                    "pass"
                };
                manifest["hooks"][phase.name()] = json!([{"name":arg,"command":program,"args":[arg],"env":{"HOOK_MARKER":"check"},"timeoutSeconds":2,"failurePolicy":"block"}]);
            }
        }
        for dir in [&service, &reference] {
            fs::create_dir_all(dir)?;
            fs::write(dir.join("service.json"), serde_json::to_vec(&manifest)?)?;
        }
        drop(lasso_state::create_private_workspace(
            base.join("workspace"),
        )?);
        let mut rt = Runtime::open(&base.join("workspace"), &catalog, custodian)?;
        let mut plan = Plan::new(observe(&rt)?);
        let mut phases = vec![];
        let mut installs = 0;
        loop {
            let before = observe(&rt)?;
            let outcome = match plan.current(&before)? {
                Step::Hook(phase) => {
                    let value =
                        rt.trial_phase("demo", phase.name(), plan.binding(&before, phase)?)?;
                    let old = Command::new("node")
                        .arg(node)
                        .arg(&reference)
                        .arg(phase.name())
                        .output()?;
                    ensure!(old.status.success(), "previous hook failed");
                    assert_eq!(value, serde_json::from_slice::<V>(&old.stdout)?);
                    assert_eq!(value["blocked"], blocked.contains(&phase));
                    phases.push(phase);
                    Outcome::Hook {
                        phase,
                        blocked: value["blocked"].as_bool().context("missing blocked")?,
                    }
                }
                Step::Install => {
                    if name == "drift" {
                        use std::io::Write;
                        fs::OpenOptions::new()
                            .append(true)
                            .open(&other)?
                            .write_all(b"changed")?;
                        assert!(plan.advance(&observe(&rt)?, Outcome::Installed).is_err());
                        break;
                    }
                    installs += 1;
                    if extraction_failed {
                        Outcome::ExtractionFailed
                    } else {
                        Outcome::Installed
                    }
                }
                terminal => {
                    assert_eq!(
                        terminal,
                        if blocked.is_empty() && !extraction_failed {
                            Step::Succeeded
                        } else {
                            Step::Failed
                        }
                    );
                    break;
                }
            };
            plan.advance(&observe(&rt)?, outcome)?;
        }
        assert_eq!(phases, expected);
        assert_eq!(installs, usize::from(!matches!(name, "pre" | "drift")));
        if name == "empty" {
            assert!(!service.join("effects").exists())
        } else {
            assert_eq!(
                fs::read(service.join("effects"))?,
                fs::read(reference.join("effects"))?
            );
        }
    }
    Ok(())
}
