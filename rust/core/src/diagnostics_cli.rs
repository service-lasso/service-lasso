//! Dormant canonical preview adapter over explicit generated observations.
//! Root resolution is lexical binding, never filesystem/source authority.
use crate::diagnostics_preview::{self, Metadata};
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer};

pub const MAX_OUTPUT: usize = 1024 * 1024;

fn nullable<'de, D, T>(input: D) -> std::result::Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(input)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Roots {
    pub services_root: String,
    pub workspace_root: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Environment {
    #[serde(deserialize_with = "nullable")]
    pub services_root: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub workspace_root: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Binding {
    pub cwd: String,
    #[serde(deserialize_with = "nullable")]
    pub defaults: Option<Roots>,
    #[serde(deserialize_with = "nullable")]
    pub environment: Option<Environment>,
}

pub struct Command {
    selected: Option<String>,
    services: Option<String>,
    workspace: Option<String>,
    json: bool,
}

pub fn bounded(args: &[String]) -> bool {
    args.len() <= 64
        && args.iter().all(|s| s.len() <= 4096 && !s.contains('\0'))
        && args.iter().map(String::len).sum::<usize>() <= 16384
}

impl Command {
    pub fn parse(args: &[String]) -> Result<Self> {
        ensure!(bounded(args), "argument quota");
        ensure!(
            args.first().map(String::as_str) == Some("diagnostics")
                && args.get(1).map(String::as_str) == Some("bundle"),
            "diagnostics bundle required"
        );
        let mut rest = args[2..].iter().peekable();
        let selected = if rest
            .peek()
            .is_some_and(|s| !s.is_empty() && !s.starts_with('-'))
        {
            rest.next().cloned().filter(|s| s != "baseline")
        } else {
            None
        };
        let mut command = Self {
            selected,
            services: None,
            workspace: None,
            json: false,
        };
        let mut preview = false;
        while let Some(word) = rest.next() {
            match word.as_str() {
                "--json" => command.json = true,
                "--preview" | "--dry-run" => preview = true,
                "--services-root" | "--workspace-root" => {
                    let value = rest
                        .next()
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| anyhow::anyhow!("root option value required"))?
                        .clone();
                    if word == "--services-root" {
                        command.services = Some(value);
                    } else {
                        command.workspace = Some(value);
                    }
                }
                _ => anyhow::bail!("unsupported diagnostics option"),
            }
        }
        ensure!(preview, "preview required");
        Ok(command)
    }

    /// Source presence and completeness are the caller's separate obligation.
    /// This function does not capture or infer any observation.
    pub fn render(&self, metadata: Metadata, binding: Binding) -> Result<String> {
        ensure!(metadata.selected == self.selected, "selected scope differs");
        let cwd = binding.cwd.as_str();
        ensure!(
            cwd.starts_with('/') && resolve("/", cwd)? == cwd,
            "normalized absolute cwd required"
        );
        let services = selected_root(
            cwd,
            self.services.as_deref(),
            binding
                .environment
                .as_ref()
                .map(|e| e.services_root.as_deref()),
            binding.defaults.as_ref().map(|d| d.services_root.as_str()),
        )?;
        let workspace = selected_root(
            cwd,
            self.workspace.as_deref(),
            binding
                .environment
                .as_ref()
                .map(|e| e.workspace_root.as_deref()),
            binding.defaults.as_ref().map(|d| d.workspace_root.as_str()),
        )?;
        ensure!(
            metadata.services_root == services && metadata.workspace_root == workspace,
            "observed roots differ"
        );
        let (data, text) = diagnostics_preview::preview(metadata)?;
        let stdout = if self.json {
            format!("{}\n", serde_json::to_string_pretty(&data)?)
        } else {
            text
        };
        ensure!(stdout.len() <= MAX_OUTPUT, "response quota");
        Ok(stdout)
    }
}

fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}')
}

fn selected_root(
    cwd: &str,
    explicit: Option<&str>,
    environment: Option<Option<&str>>,
    fallback: Option<&str>,
) -> Result<String> {
    let candidate = match explicit {
        Some(value) => Some(value),
        None => environment.ok_or_else(|| anyhow::anyhow!("environment unavailable"))?,
    };
    let value = candidate.map(trim).filter(|s| !s.is_empty());
    let value = value
        .or(fallback)
        .ok_or_else(|| anyhow::anyhow!("default unavailable"))?;
    ensure!(!trim(value).is_empty(), "empty default");
    resolve(cwd, value)
}

fn resolve(cwd: &str, value: &str) -> Result<String> {
    ensure!(value.len() <= 4096 && !value.contains('\0'), "root quota");
    let mut components = Vec::new();
    if !value.starts_with('/') {
        components.extend(cwd.split('/').filter(|s| !s.is_empty()));
    }
    for part in value.split('/') {
        match part {
            "" | "." => (),
            ".." => {
                components.pop();
            }
            part => components.push(part),
        }
    }
    let root = format!("/{}", components.join("/"));
    ensure!(root.len() <= 4096, "resolved root quota");
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_environment_never_means_empty_or_default() {
        assert!(selected_root("/work", None, None, Some("./services")).is_err());
        assert_eq!(
            selected_root("/work", Some("owned"), None, None).unwrap(),
            "/work/owned"
        );
        assert!(selected_root("/work", Some(" "), Some(Some("ignored")), None).is_err());
        assert_eq!(
            selected_root(
                "/work",
                Some("\u{feff} "),
                Some(Some("ignored")),
                Some("./services")
            )
            .unwrap(),
            "/work/services"
        );
    }

    #[test]
    fn preview_and_separate_option_values_are_bound_without_effects() {
        let args = |words: &[&str]| words.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(Command::parse(&args(&["diagnostics", "bundle", "--json"])).is_err());
        let command = Command::parse(&args(&[
            "diagnostics",
            "bundle",
            "baseline",
            "--dry-run",
            "--workspace-root",
            "--json",
        ]))
        .unwrap();
        assert!(!command.json);
        assert_eq!(command.workspace.as_deref(), Some("--json"));
        assert!(command.selected.is_none());
        assert_eq!(
            resolve("/root", "missing/../target").unwrap(),
            "/root/target"
        );
    }

    #[test]
    fn root_environment_nullable_fields_are_required_and_closed() {
        for raw in [
            r#"{}"#,
            r#"{"servicesRoot":null}"#,
            r#"{"servicesRoot":null,"workspaceRoot":null,"token":"private"}"#,
        ] {
            assert!(serde_json::from_str::<Environment>(raw).is_err());
        }
        assert!(
            serde_json::from_str::<Environment>(r#"{"servicesRoot":null,"workspaceRoot":null}"#)
                .is_ok()
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn pretty_response_quota_is_checked_after_valid_compact_projection() {
        let services = (0..8).map(|i| serde_json::json!({
            "id":format!("service{i}"),"root":format!("/services/service{i}"),
            "envKeys":(0..512).map(|j|format!("{}{j}","A".repeat(238))).collect::<Vec<_>>(),
            "globalenvKeys":[],"brokerPresent":false,"commandRedacted":false,"totals":[0,0,0]
        })).collect::<Vec<_>>();
        let raw = serde_json::json!({"generatedAt":"2026-12-27T00:00:00.000Z","version":"0.1.0",
            "servicesRoot":"/services","workspaceRoot":"/workspace","selected":null,"services":services});
        assert!(serde_json::to_vec(&raw).unwrap().len() < MAX_OUTPUT);
        let metadata = || serde_json::from_value::<Metadata>(raw.clone()).unwrap();
        let (compact, _) = diagnostics_preview::preview(metadata()).unwrap();
        assert!(serde_json::to_vec(&compact).unwrap().len() <= MAX_OUTPUT);
        assert!(serde_json::to_string_pretty(&compact).unwrap().len() + 1 > MAX_OUTPUT);
        let args = [
            "diagnostics",
            "bundle",
            "--preview",
            "--services-root",
            "/services",
            "--workspace-root",
            "/workspace",
            "--json",
        ]
        .map(str::to_owned);
        let error = Command::parse(&args)
            .unwrap()
            .render(
                metadata(),
                Binding {
                    cwd: "/".into(),
                    defaults: None,
                    environment: None,
                },
            )
            .unwrap_err();
        assert_eq!(error.to_string(), "response quota");
    }
}
