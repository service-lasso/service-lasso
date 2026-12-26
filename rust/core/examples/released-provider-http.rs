//! Declared-release rehearsal only; no publication or existing workspace adoption.
use anyhow::{Result, ensure};
use lasso_catalog::{Host, Installer, resolve};
use lasso_native::runtime::{Runtime, inbox};
use lasso_state::{Change, create_private_workspace};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    ensure!(
        args.len() == 4
            || (args.len() == 5
                && matches!(args[4].as_str(), "select-only" | "acquire-diagnostic")),
        "fixture arguments required"
    );
    let parent = Path::new(&args[1]);
    let id = &args[2];
    ensure!(
        parent.is_absolute() && matches!(id.as_str(), "@node" | "@python" | "@java"),
        "fixture scope"
    );
    let meta = fs::symlink_metadata(parent)?;
    ensure!(
        meta.is_dir() && !meta.file_type().is_symlink(),
        "plain fixture parent required"
    );
    ensure!(
        fs::read(parent.join("RELEASED-PROVIDER-FIXTURE"))? == b"declared-provider-http-v1\n",
        "fixture marker"
    );
    let workspace = parent.join("workspace");
    let services = parent.join("services");
    ensure!(
        [&workspace, &services]
            .iter()
            .all(|p| fs::symlink_metadata(p)
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)),
        "NEW fixture required"
    );
    let custodian = Path::new(&args[3]);
    ensure!(custodian.is_absolute(), "absolute custodian required");
    let provider: Value = serde_json::from_slice(&fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../services")
            .join(id)
            .join("service.json"),
    )?)?;
    if cfg!(target_os = "linux") && id == "@python" {
        let error = resolve(&provider, &Host::current())
            .expect_err("Python must remain unsupported on Linux");
        ensure!(
            error.to_string() == "artifact_platform_unsupported",
            "unexpected platform refusal"
        );
        println!("{}", json!({"hostUnsupported":true,"noEffects":true}));
        return Ok(());
    }
    let selection = resolve(&provider, &Host::current())
        .map_err(|_| anyhow::anyhow!("declared selection unavailable"))?;
    if args.len() == 5 && args[4] == "select-only" {
        println!(
            "{}",
            json!({"selection":selection,"declarationSha256":format!("{:x}",Sha256::digest(serde_json::to_vec(&provider)?)),"selectionOnly":true,"noEffects":true})
        );
        return Ok(());
    }
    let program = parent.join("program");
    let arguments = if id == "@node" {
        json!([program.join("consumer.js")])
    } else {
        json!(["-cp", program, "ProviderProof"])
    };
    let consumer = json!({"id":"consumer","name":"Declared runtime consumer","execservice":id,"depend_on":[id],"args":arguments,"env":{"MARKER":"consumer"}});
    for manifest in [&provider, &consumer] {
        let dir = services.join(manifest["id"].as_str().unwrap());
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("service.json"), serde_json::to_vec(manifest)?)?;
    }
    let mut ws = create_private_workspace(&workspace)?;
    let fresh = inbox::fresh_inbox_document(&ws)?;
    ws.commit(0, vec![Change::put(inbox::KEY, fresh)])?;
    drop(ws);
    let mut rt = Runtime::open(&workspace, &services, custodian)?;
    if args.len() == 5 {
        let cache = rt
            .physical_root()
            .join(".service-lasso/native-state/services/artifacts");
        match Installer::new(&cache)
            .and_then(|installer| installer.acquire(&selection, true, false))
        {
            Ok(receipt) => println!(
                "{}",
                json!({"catalogOnly":true,"acquired":true,"sha256":receipt.sha256})
            ),
            Err(error) => {
                fs::write(parent.join("acquisition-diagnostic"), error.to_string())?;
                anyhow::bail!("catalog diagnostic refused");
            }
        }
        return Ok(());
    }
    let installed = rt.dispatch(serde_json::from_value(
        json!({"action":"install","serviceId":id,"generation":rt.revision(),"offline":false}),
    )?)?;
    rt.dispatch(serde_json::from_value(
        json!({"action":"configure","serviceId":id,"generation":rt.revision(),"offline":true}),
    )?)?;
    ensure!(
        !rt.running(id) && !rt.running("consumer"),
        "unexpected fixture child"
    );
    println!(
        "{}",
        json!({"declaredRelease":true,"providers":1,"consumers":1,"configured":true,"selection":selection,"declarationSha256":format!("{:x}",Sha256::digest(serde_json::to_vec(&provider)?)),"installed":installed})
    );
    Ok(())
}
