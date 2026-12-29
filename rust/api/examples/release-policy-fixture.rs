//! Acceptance-only trusted restore controller for a marked disposable workspace.
use anyhow::{Result, ensure};
use lasso_native::runtime::Runtime;
use std::path::Path;
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    ensure!(
        args.len() == 5,
        "workspace, catalog, custodian and operation required"
    );
    let root = Path::new(&args[1]);
    ensure!(root.is_absolute(), "absolute fixture workspace required");
    ensure!(
        std::fs::read(root.parent().unwrap().join("UPDATE-HTTP-FIXTURE"))?
            == b"generated-update-http-v1\n",
        "fixture marker required"
    );
    let mut runtime = Runtime::open(root, Path::new(&args[2]), Path::new(&args[3]))?;
    if args[4] == "restore" {
        runtime.restore_release(runtime.revision(), "pinned")?;
        ensure!(runtime.release_rollback_readiness("pinned")["status"] == "warning");
    } else {
        ensure!(args[4] == "deny-stale", "unknown operation");
        let revision = runtime.revision();
        ensure!(runtime.release_rollback_readiness("pinned")["status"] == "blocked");
        ensure!(runtime.restore_release(revision, "pinned").is_err());
        ensure!(
            runtime.revision() == revision,
            "refused restoration wrote state"
        );
    }
    Ok(())
}
