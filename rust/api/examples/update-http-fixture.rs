//! Acceptance-only initializer: never adopts an existing runtime or Inbox.
use anyhow::{Result, ensure};
use lasso_native::runtime::inbox;
use lasso_state::{Change, create_private_workspace};
use std::path::Path;
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    ensure!(
        args.len() == 2 || args.len() == 3,
        "disposable workspace required"
    );
    let root = Path::new(&args[1]);
    ensure!(root.is_absolute(), "NEW absolute workspace required");
    let parent = root
        .parent()
        .ok_or_else(|| anyhow::anyhow!("parent required"))?;
    ensure!(
        std::fs::read(parent.join("UPDATE-HTTP-FIXTURE"))? == b"generated-update-http-v1\n",
        "fixture marker required"
    );
    if args.len() == 3 {
        ensure!(args[2] == "inspect", "unknown fixture command");
        let ws = lasso_state::Workspace::open(root)?;
        let saved = ws.read("lifecycle-v1")?.unwrap();
        let releases = ws.read("service-releases-v1")?.unwrap();
        let active = &releases["pinned"]["active"];
        ensure!(
            active["tag"] == "v2" && active["sha256"] == saved["installed"]["pinned"],
            "persisted selection mismatch"
        );
        let audit = saved["audit"].as_array().unwrap();
        ensure!(
            audit
                .iter()
                .any(|r| r["action"] == "update" && r["ok"] == true),
            "success audit missing"
        );
        ensure!(
            audit
                .iter()
                .filter(|r| r["action"] == "update" && r["ok"] == false)
                .count()
                == 4,
            "failure audit missing"
        );
        let source = ws.read(inbox::KEY)?.unwrap();
        let items: Vec<_> = source["items"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|b| b.as_object().unwrap().values())
            .collect();
        ensure!(
            items
                .iter()
                .filter(|r| r["type"] == "update" && r["severity"] == "error")
                .count()
                == 4,
            "failure Inbox missing"
        );
        ensure!(
            items
                .iter()
                .filter(|r| r["type"] == "update" && r["severity"] == "success")
                .count()
                == 2,
            "download/install Inbox missing"
        );
        ensure!(
            items
                .iter()
                .filter(|r| r["type"] == "update" && r["severity"] == "info")
                .count()
                == 1,
            "availability Inbox missing"
        );
        return Ok(());
    }
    ensure!(!root.exists(), "NEW workspace required");
    let mut ws = create_private_workspace(root)?;
    let source = inbox::fresh_inbox_document(&ws)?;
    ws.commit(0, vec![Change::put(inbox::KEY, source)])?;
    Ok(())
}
