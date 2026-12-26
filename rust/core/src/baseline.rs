//! Read-only checkout bootstrap decisions. No acquisition or process authority.
use crate::manifest::Inventory;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;

const IDS: [&str; 12] = [
    "@archive",
    "@java",
    "@localcert",
    "@nginx",
    "@traefik",
    "@node",
    "@python",
    "@secretsbroker",
    "echo-service",
    "@serviceadmin",
    "@tui",
    "@cli",
];

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub enum Step {
    Disabled,
    Unsupported,
    Install,
    Configure,
    Setup,
    Running,
    AwaitSetup,
    Provider,
    NoCommand,
    Start,
}

/// Read anew after each completed action under the same generation.
/// setup_checked means this invocation evaluated the declared steps.
#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields, default, rename_all = "camelCase")]
pub struct Observation {
    pub installed: bool,
    pub configured: bool,
    pub setup_checked: bool,
    pub running: bool,
    pub managed: bool,
    pub artifact_command: bool,
}

pub struct Entry<'a> {
    pub id: &'a str,
    manifest: &'a Value,
    supported: bool,
}

impl Entry<'_> {
    pub fn next(&self, state: &Observation, setup_blocked: bool) -> Step {
        let m = self.manifest;
        let provider = m["role"] == "provider";
        if !provider && m["enabled"] == false {
            return Step::Disabled;
        }
        if !self.supported {
            return Step::Unsupported;
        }
        if !state.installed {
            return Step::Install;
        }
        if !state.configured {
            return Step::Configure;
        }
        if !state.setup_checked
            && m["setup"]["steps"]
                .as_object()
                .is_some_and(|s| !s.is_empty())
        {
            return Step::Setup;
        }
        if state.running || state.managed {
            return Step::Running;
        }
        if setup_blocked && !matches!(self.id, "@node" | "@serviceadmin") {
            return Step::AwaitSetup;
        }
        if provider {
            return Step::Provider;
        }
        if state.artifact_command
            || ["execservice", "executable"]
                .iter()
                .any(|k| m[*k].as_str().is_some_and(|s| !s.is_empty()))
        {
            Step::Start
        } else {
            Step::NoCommand
        }
    }
}

/// Filter only after the complete graph has passed dependency validation.
pub fn checkout(inventory: &Inventory) -> Result<Vec<Entry<'_>>> {
    for id in IDS {
        ensure!(
            inventory.services.contains_key(id),
            "missing baseline service {id}"
        );
    }
    let plan = inventory.graph.plan();
    let order = plan["globalStartupOrder"]["ok"]
        .as_array()
        .context("invalid baseline dependency graph")?;
    let hosts = plan["platforms"]["ok"]
        .as_array()
        .context("missing host decisions")?;
    let mut entries = Vec::new();
    for key in order {
        let id = key.as_str().context("missing graph identity")?;
        if !IDS.contains(&id) {
            continue;
        }
        let (id, manifest) = inventory
            .services
            .get_key_value(id)
            .context("missing manifest")?;
        let host = hosts
            .iter()
            .find(|h| h["id"] == id.as_str())
            .context("missing host decision")?;
        let platforms = &manifest["artifact"]["platforms"];
        let steps = &manifest["setup"]["steps"];
        ensure!(steps.is_null() || steps.is_object(), "invalid setup steps");
        ensure!(
            platforms.is_null() || platforms.is_object(),
            "invalid platforms"
        );
        entries.push(Entry {
            id,
            manifest,
            supported: platforms.is_null() || host["selection"]["definition"].is_object(),
        });
    }
    ensure!(entries.len() == IDS.len(), "incomplete baseline");
    Ok(entries)
}
