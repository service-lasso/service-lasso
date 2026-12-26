//! Native metrics provenance. A pristine marker contains no initialized counts.
use anyhow::{Result, ensure};
use lasso_state::Workspace;
use serde_json::{Value, json};

pub const KEY: &str = "service-metrics-v1";

/// Evaluated by a trusted NEW-root initializer before its first atomic commit.
/// This function does not mutate state or infer pristine history from key names.
pub fn fresh_metrics_document(workspace: &Workspace) -> Result<Value> {
    let snapshot = workspace.snapshot()?;
    ensure!(
        snapshot.generation == 0 && snapshot.documents.is_empty(),
        "metrics source is not fresh"
    );
    Ok(json!({"version":1,"state":"pristine"}))
}
