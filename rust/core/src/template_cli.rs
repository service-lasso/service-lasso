//! Dormant template argv/render adapter. Supplied snapshots grant no discovery authority.
use anyhow::{Result, ensure};
use serde_json::{Value, json};

pub struct Command {
    core: String,
    target: String,
    json: bool,
}
pub struct Rendered {
    pub stdout: String,
    pub exit_code: u8,
}
impl Command {
    pub fn parse(args: &[String]) -> Result<Self> {
        ensure!(
            args.len() <= 64 && args.iter().map(String::len).sum::<usize>() <= 16384,
            "template argument limit"
        );
        ensure!(
            args.first().map(String::as_str) == Some("template")
                && args.get(1).map(String::as_str) == Some("check-upgrade"),
            "invalid template action"
        );
        let target = args
            .get(2)
            .filter(|s| !s.is_empty() && !s.starts_with('-'))
            .ok_or_else(|| anyhow::anyhow!("template target required"))?
            .clone();
        let mut command = Self {
            core: "./services".into(),
            target,
            json: false,
        };
        let mut rest = args[3..].iter();
        while let Some(arg) = rest.next() {
            match arg.as_str() {
                "--json" => command.json = true,
                "--core-services-root" | "--services-root" | "--workspace-root" => {
                    let value = rest
                        .next()
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| anyhow::anyhow!("template option value required"))?;
                    if arg == "--core-services-root" {
                        command.core = value.clone();
                    }
                }
                _ => anyhow::bail!("invalid template option"),
            }
        }
        Ok(command)
    }
    pub fn core_root(&self) -> &str {
        &self.core
    }
    pub fn target_root(&self) -> &str {
        &self.target
    }
    pub fn render(
        &self,
        current_services: Vec<Value>,
        target_services: Vec<Value>,
    ) -> Result<Rendered> {
        let report = super::template::report(&super::template::Request {
            current_core_root: self.core.clone(),
            target_services_root: self.target.clone(),
            current_services,
            target_services,
        })?;
        let mut result = json!({"action":"check-upgrade"});
        result
            .as_object_mut()
            .unwrap()
            .extend(report.as_object().unwrap().clone());
        let stdout = if self.json {
            format!("{}\n", serde_json::to_string_pretty(&result)?)
        } else {
            display(&result)?
        };
        ensure!(stdout.len() <= 4 * 1024 * 1024, "template output limit");
        Ok(Rendered {
            stdout,
            exit_code: u8::from(result["ok"] != true),
        })
    }
}
fn shown(value: &Value) -> Result<&str> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("template text required"))?;
    ensure!(s.len() <= 16384 && !s.chars().any(|c| c.is_control()
        || matches!(c, '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')),
        "unsafe template display text");
    Ok(s)
}
fn display(v: &Value) -> Result<String> {
    let mut out = format!(
        "[service-lasso] template upgrade compatibility {}\n- status: {}\n- targetServicesRoot: {}\n- checkedProviders: {}\n- findings: errors={} warnings={}\n",
        if v["ok"] == true {
            "checked"
        } else {
            "blocked"
        },
        shown(&v["status"])?,
        shown(&v["targetServicesRoot"])?,
        v["checkedProviders"],
        v["summary"]["errors"],
        v["summary"]["warnings"]
    );
    for row in v["providers"].as_array().unwrap() {
        out.push_str(&format!(
            "- {}: {}\n",
            shown(&row["serviceId"])?,
            shown(&row["status"])?
        ));
    }
    for row in v["findings"].as_array().unwrap() {
        out.push_str(&format!(
            "- {} {}: {} - {}\n",
            shown(&row["severity"])?,
            shown(&row["serviceId"])?,
            shown(&row["kind"])?,
            shown(&row["hint"])?
        ));
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn parse(args: &[&str]) -> Result<Command> {
        Command::parse(&args.iter().map(|s| (*s).into()).collect::<Vec<_>>())
    }
    #[test]
    fn canonical_values_are_not_trimmed_and_only_core_root_affects_template() {
        let c = parse(&[
            "template",
            "check-upgrade",
            " target ",
            "--services-root",
            "ignored",
            "--workspace-root",
            "ignored2",
            "--core-services-root",
            "first",
            "--core-services-root",
            "--json",
            "--json",
        ])
        .unwrap();
        assert_eq!(c.target_root(), " target ");
        assert_eq!(c.core_root(), "--json");
        assert!(c.json);
        assert_eq!(
            parse(&["template", "check-upgrade", "target"])
                .unwrap()
                .core_root(),
            "./services"
        );
    }
    #[test]
    fn malformed_shape_and_unrelated_flags_refuse_without_echo() {
        for args in [
            vec![],
            vec!["template"],
            vec!["template", "other", "target"],
            vec!["template", "check-upgrade", ""],
            vec!["template", "check-upgrade", "--json"],
            vec!["template", "check-upgrade", "target", "--"],
            vec!["template", "check-upgrade", "target", "--port", "1"],
            vec![
                "template",
                "check-upgrade",
                "target",
                "--core-services-root",
                "",
            ],
        ] {
            assert!(parse(&args).is_err());
        }
        assert!(Command::parse(&vec!["x".repeat(16385)]).is_err());
    }
    #[test]
    fn checked_text_and_json_have_closed_output_and_display_refuses_controls() {
        let c = parse(&["template", "check-upgrade", "target"]).unwrap();
        let rendered = c.render(vec![], vec![]).unwrap();
        assert_eq!(rendered.exit_code, 0);
        assert!(
            rendered
                .stdout
                .starts_with("[service-lasso] template upgrade compatibility checked\n")
        );
        let c = parse(&["template", "check-upgrade", "target", "--json"]).unwrap();
        let v: Value = serde_json::from_str(&c.render(vec![], vec![]).unwrap().stdout).unwrap();
        assert_eq!(v["action"], "check-upgrade");
        assert!(shown(&json!("unsafe\nline")).is_err());
    }
}
