//! Generated-only handover. No process identity is portable between owners.
use super::*;
use lasso_native::manifest::Inventory;

const SCHEMA: &str = "service-lasso.runtime-startup-settings.v1";
const BACKUP: &str = "startup-rehearsal-backup";
const SETTING: &str = "runtime-startup-v1";

pub(super) fn execute(root: &Path, target: &mut Workspace, args: &[String]) -> Result<()> {
    let folder = root.join("legacy/.service-lasso");
    safe(&folder, true)?;
    let file = folder.join("runtime-startup-settings.json");
    let bytes = read(&file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            fs::symlink_metadata(&file)?.mode() & 0o077 == 0,
            "private settings required"
        );
    }
    let envelope = lasso_state::decode_bounded_json(&bytes)?;
    ensure!(
        envelope.as_object().is_some_and(|v| v.len() == 3)
            && envelope["version"] == 1
            && envelope["protection"] == "owner-only-file",
        "unsupported startup envelope"
    );
    let old = &envelope["payload"];
    ensure!(
        old.as_object().is_some_and(|v| v.len() == 2)
            && old["schema"] == SCHEMA
            && old["autostart"].is_boolean(),
        "unsupported startup setting"
    );
    let digest = Inventory::load(&root.join("catalog"))?.digest;
    let backup = json!({"root":root,"digest":digest,"sha256":hash(&bytes),"original":String::from_utf8(bytes)?});
    let approval = hash(&serde_json::to_vec(&backup)?);
    let revision = target.generation()?;
    let command = args[2].as_str();
    if command == "startup-plan" {
        println!(
            "{}",
            json!({"approval":approval,"generation":revision,"enabled":old["autostart"]})
        );
        return Ok(());
    }
    ensure!(
        args.get(3) == Some(&approval),
        "startup plan changed or unapproved"
    );
    let expected = args
        .get(4)
        .ok_or_else(|| anyhow::anyhow!("generation required"))?
        .parse::<u64>()?;
    ensure!(expected == revision, "stale startup generation");
    let setting = |enabled: bool| json!({"enabled":enabled,"digest":digest});
    let lifecycle = target
        .read("lifecycle-v1")?
        .ok_or_else(|| anyhow::anyhow!("clean native shutdown required"))?;
    ensure!(
        lifecycle["phase"] == "stopped"
            && lifecycle["desired"] == json!([])
            && lifecycle["owners"] == json!({})
            && lifecycle["suspended"] == json!([])
            && lifecycle["pending"].is_null()
            && lifecycle["root"] == root.join("catalog").to_str().unwrap()
            && lifecycle["digest"] == digest,
        "unresolved native custody"
    );
    if command == "startup-import" && target.read(BACKUP)?.is_none() {
        ensure!(
            target.snapshot()?.documents.len() == 1
                && lifecycle["launches"] == json!({})
                && lifecycle["audit"] == json!([]),
            "nonempty startup destination"
        );
        target.commit(
            revision,
            vec![
                Change::put(BACKUP, backup.clone()),
                Change::put(SETTING, setting(old["autostart"] == true)),
            ],
        )?;
    }
    ensure!(
        target.read(BACKUP)?.as_ref() == Some(&backup),
        "startup backup conflict"
    );
    let current = target
        .read(SETTING)?
        .ok_or_else(|| anyhow::anyhow!("missing startup setting"))?;
    ensure!(
        current == setting(true) || current == setting(false),
        "invalid native setting"
    );
    match command {
        "startup-disable" if current["enabled"] == true => {
            target.commit(revision, vec![Change::put(SETTING, setting(false))])?;
        }
        "startup-export" => {
            let dest = root.join("previous-reader");
            safe(&dest, true)?;
            let dir = dest.join(".service-lasso");
            safe(&dir, true)?;
            let output = dir.join("runtime-startup-settings.json");
            let next = serde_json::to_vec(
                &json!({"version":1,"protection":"owner-only-file","payload":{"schema":SCHEMA,"autostart":current["enabled"]}}),
            )?;
            match fs::symlink_metadata(&output) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    publish(&output, &next, args.get(5).map(String::as_str))?
                }
                Ok(_) => ensure!(read(&output)? == next, "conflicting previous-reader output"),
                Err(e) => return Err(e.into()),
            }
            ensure!(read(&output)? == next, "startup export mismatch");
        }
        _ => {}
    }
    println!(
        "{}",
        json!({"generation":target.generation()?,"enabled":target.read(SETTING)?.unwrap()["enabled"]})
    );
    Ok(())
}
