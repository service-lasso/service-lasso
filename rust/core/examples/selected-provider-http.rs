//! New generated fixtures only. Never adopts a workspace or a runtime distribution.
use anyhow::{Result, ensure};
use lasso_catalog::{Host, Receipt, resolve};
use lasso_native::runtime::{Runtime, inbox};
use lasso_state::{Change, create_private_workspace};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    ensure!(args.len() == 5, "fixture arguments required");
    let parent = Path::new(&args[1]);
    let id = &args[2];
    ensure!(
        parent.is_absolute() && matches!(id.as_str(), "@node" | "@python" | "@java"),
        "fixture scope"
    );
    ensure!(
        fs::read(parent.join("SELECTED-PROVIDER-FIXTURE"))? == b"generated-provider-http-v1\n",
        "fixture marker"
    );
    let parent_meta = fs::symlink_metadata(parent)?;
    ensure!(
        parent_meta.is_dir() && !parent_meta.file_type().is_symlink(),
        "plain fixture parent required"
    );
    let workspace = parent.join("workspace");
    let services = parent.join("services");
    ensure!(
        fs::symlink_metadata(&workspace).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            && fs::symlink_metadata(&services)
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
        "NEW fixture required"
    );
    let program = Path::new(&args[3]);
    let custodian = Path::new(&args[4]);
    ensure!(
        program.is_absolute() && custodian.is_absolute(),
        "absolute companions required"
    );
    let bytes = fs::read(program)?;
    let digest = hash(&bytes);
    let declared: Value = serde_json::from_slice(&fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../services")
            .join(id)
            .join("service.json"),
    )?)?;
    let key = match id.as_str() {
        "@node" => "NODE",
        "@python" => "PYTHON",
        _ => "JAVA",
    };
    let name = if cfg!(windows) {
        "fixture.exe"
    } else {
        "fixture"
    };
    let provider = json!({"id":id,"name":"Generated selected provider","version":"1","role":"provider","globalenv":declared["globalenv"],"env":{"MARKER":"provider"},"artifact":{"kind":"archive","source":{"type":"github-release","repo":"example/runtime","tag":"v1"},"platforms":{"default":{"command":name,"archiveType":"zip","assetName":"fixture.zip","sha256":digest}}}});
    let consumer = json!({"id":"consumer","name":"Generated consumer","execservice":id,"depend_on":[id],"args":["provider-alias",key],"env":{"MARKER":"consumer","ALIAS_COMMAND":format!("${{{key}}}"),"ALIAS_ROOT":format!("${{{key}_HOME}}")}});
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
    let selection = resolve(&provider, &Host::current())
        .map_err(|_| anyhow::anyhow!("fixture selection unavailable"))?;
    let entry = rt
        .physical_root()
        .join(".service-lasso/native-state/services/artifacts")
        .join(hash(&serde_json::to_vec(&selection)?));
    let root = entry.join("payload");
    fs::create_dir_all(&root)?;
    let command = root.join(name);
    fs::copy(program, &command)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&command, fs::Permissions::from_mode(0o700))?;
    }
    let receipt = Receipt {
        selection,
        sha256: digest.clone(),
        size: bytes.len() as u64,
        root,
        command,
        args: vec![],
        reused: false,
        files: [(name.into(), digest)].into(),
    };
    fs::write(entry.join("receipt.json"), serde_json::to_vec(&receipt)?)?;
    for action in ["install", "configure"] {
        rt.dispatch(serde_json::from_value(
            json!({"action":action,"serviceId":id,"generation":rt.revision(),"offline":true}),
        )?)?;
    }
    ensure!(
        !rt.running(id) && !rt.running("consumer"),
        "unexpected fixture child"
    );
    println!(
        "{}",
        json!({"generatedVerifiedCache":true,"providers":1,"consumers":1,"configured":true,"releasedDistribution":false})
    );
    Ok(())
}
