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
