//! Dormant command rendering over supplied facts; never native verification authority.
use anyhow::{Result, ensure};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rendered {
    pub stdout: String,
    pub command_exit: u8,
}

pub struct Options<'a> {
    pub manifest_path: &'a str,
    pub assets_root: &'a str,
    pub release_version: Option<&'a str>,
    json: bool,
}
pub fn parse(argv: &[String]) -> Result<Options<'_>> {
    ensure!(
        argv.len() <= 64
            && argv.iter().all(|a| a.len() <= 4096 && !a.contains('\0'))
            && argv.iter().map(String::len).sum::<usize>() <= 65536,
        "release argv limit"
    );
    ensure!(
        argv.first().map(String::as_str) == Some("release")
            && argv.get(1).map(String::as_str) == Some("verify-manifest"),
        "release command required"
    );
    let manifest = argv
        .get(2)
        .filter(|s| !s.is_empty() && !s.starts_with('-'))
        .ok_or_else(|| anyhow::anyhow!("manifest argument required"))?;
    let mut assets = None;
    let mut release = None;
    let mut json = false;
    let mut i = 3;
    while i < argv.len() {
        let option = &argv[i];
        i += 1;
        if option == "--json" {
            json = true;
            continue;
        }
        ensure!(
            matches!(
                option.as_str(),
                "--assets-root" | "--release-version" | "--services-root" | "--workspace-root"
            ),
            "unsupported release option"
        );
        let value = argv
            .get(i)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow::anyhow!("missing release option value"))?;
        i += 1;
        match option.as_str() {
            "--assets-root" => assets = Some(value.as_str()),
            "--release-version" => release = Some(value.as_str()),
            _ => (),
        }
    }
    let default_assets = std::path::Path::new(manifest)
        .parent()
        .and_then(|p| p.to_str())
        .ok_or_else(|| anyhow::anyhow!("normalized manifest required"))?;
    Ok(Options {
        manifest_path: manifest,
        assets_root: assets.unwrap_or(default_assets),
        release_version: release,
        json,
    })
}
pub fn project(argv: &[String], frame: super::release_report::Frame) -> Result<Rendered> {
    let options = parse(argv)?;
    ensure!(
        options.manifest_path == frame.manifest_path
            && options.assets_root == frame.assets_root
            && options.release_version == frame.release_version.as_deref(),
        "supplied argv binding mismatch"
    );
    let mut report = super::release_report::project(frame)?;
    // The report projector preserves values; these two canonical CLI findings
    // insert platform before assetName, unlike checksum-resolution findings.
    for finding in report["findings"].as_array_mut().unwrap() {
        if matches!(
            finding["code"].as_str(),
            Some("checksum-mismatch" | "missing-release-asset")
        ) {
            let object = finding.as_object_mut().unwrap();
            if let Some(asset) = object.shift_remove("assetName") {
                object.insert("assetName".into(), asset);
            }
        }
    }
    let ok = report["ok"]
        .as_bool()
        .ok_or_else(|| anyhow::anyhow!("report outcome required"))?;
    let stdout = if options.json {
        {
            let mut command = serde_json::Map::new();
            command.insert("action".into(), Value::String("verify-manifest".into()));
            command.extend(report.as_object().unwrap().clone());
            format!("{}\n", serde_json::to_string_pretty(&command)?)
        }
    } else {
        text(&report)?
    };
    ensure!(
        stdout.len() <= 4 * 1024 * 1024,
        "rendered release output limit"
    );
    Ok(Rendered {
        stdout,
        command_exit: u8::from(!ok),
    })
}
fn label(value: &Value) -> &str {
    value.as_str().unwrap_or("unknown")
}
fn text(report: &Value) -> Result<String> {
    use std::fmt::Write;
    let mut out = String::new();
    writeln!(
        out,
        "[service-lasso] release manifest {}",
        if report["ok"] == true {
            "verified"
        } else {
            "verification blocked"
        }
    )?;
    writeln!(out, "- service: {}", label(&report["service"]["id"]))?;
    writeln!(out, "- version: {}", label(&report["service"]["version"]))?;
    writeln!(
        out,
        "- releaseVersion: {}",
        label(&report["releaseVersion"])
    )?;
    writeln!(out, "- assetsRoot: {}", label(&report["assetsRoot"]))?;
    writeln!(
        out,
        "- assets: {}/{}",
        report["summary"]["presentAssets"], report["summary"]["expectedAssets"]
    )?;
    writeln!(
        out,
        "- checksumsVerified: {}",
        report["summary"]["checksumsVerified"]
    )?;
    writeln!(
        out,
        "- findings: errors={} warnings={}",
        report["summary"]["errors"], report["summary"]["warnings"]
    )?;
    for asset in report["assets"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("report assets required"))?
    {
        writeln!(
            out,
            "- {}: {} asset={} checksum={}",
            label(&asset["platform"]),
            label(&asset["assetName"]),
            label(&asset["status"]),
            label(&asset["checksum"]["status"])
        )?;
    }
    for finding in report["findings"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("report findings required"))?
    {
        let platform = finding["platform"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|p| format!(" {p}"))
            .unwrap_or_default();
        writeln!(
            out,
            "- {}{platform}: {} - {}",
            label(&finding["severity"]),
            label(&finding["code"]),
            label(&finding["message"])
        )?;
    }
    Ok(out)
}
