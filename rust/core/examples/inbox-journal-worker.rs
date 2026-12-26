//! Generated-only interruption fixture using the production Inbox transition.
#[allow(dead_code)]
#[path = "../src/runtime/inbox.rs"]
mod inbox;
use std::{io::Write, path::PathBuf};
fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    anyhow::ensure!(args.len() == 3, "fixture root and pause phase required");
    let root = PathBuf::from(&args[1]);
    let parent = root
        .parent()
        .ok_or_else(|| anyhow::anyhow!("generated fixture required"))?;
    anyhow::ensure!(
        root.is_absolute()
            && parent
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with("lasso-inbox-test-"))
            && std::fs::read(parent.join("INBOX-FIXTURE"))? == b"generated-inbox-only-v1\n",
        "generated fixture required"
    );
    let mut workspace = lasso_state::Workspace::open(&root)?;
    let snapshot = workspace.snapshot()?;
    let raw = workspace
        .read(inbox::KEY)?
        .ok_or_else(|| anyhow::anyhow!("source required"))?;
    let id = raw["items"]
        .as_array()
        .and_then(|b| b.iter().find_map(|v| v.as_object()?.keys().next()))
        .ok_or_else(|| anyhow::anyhow!("observation required"))?
        .clone();
    let mut source = inbox::Source::load(Some(raw));
    source.transition(&id, inbox::Transition::Read)?;
    let mut lifecycle = workspace
        .read("lifecycle-v1")?
        .ok_or_else(|| anyhow::anyhow!("lifecycle required"))?;
    lifecycle["phase"] = serde_json::json!("inbox_transition");
    lifecycle["pending"] = serde_json::Value::Null;
    workspace.commit_observed(
        snapshot.generation,
        vec![
            lasso_state::Change::put(inbox::KEY, source.document()?.unwrap()),
            lasso_state::Change::put("lifecycle-v1", lifecycle),
        ],
        |phase| {
            if args[2] == format!("{phase:?}") {
                println!("PAUSED");
                std::io::stdout().flush().unwrap();
                loop {
                    std::thread::park();
                }
            }
        },
    )?;
    Ok(())
}
