//! Local-only preview. No log contents, environment values or command arguments enter this type.
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashSet, fmt::Write, path::Path};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Metadata {
    pub generated_at: String,
    pub version: String,
    pub services_root: String,
    pub workspace_root: String,
    pub selected: Option<String>,
    pub services: Vec<Service>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Service {
    pub id: String,
    pub root: String,
    pub env_keys: Vec<String>,
    pub globalenv_keys: Vec<String>,
    pub broker_present: bool,
    pub command_redacted: bool,
    /// Complete nonblank line counts, in service, stdout, stderr order.
    pub totals: [u64; 3],
}

fn label(s: &str, limit: usize) -> Result<()> {
    ensure!(
        !s.trim().is_empty() && s.len() <= limit && !s.chars().any(char::is_control),
        "invalid preview label"
    );
    Ok(())
}

fn directory(id: &str) -> Result<String> {
    label(id, 256)?;
    ensure!(
        !id.contains(['/', '\\']) && !id.ends_with('.'),
        "ambiguous service name"
    );
    let mut name = String::new();
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            name.push(byte as char);
        } else {
            write!(name, "_{byte:02X}")?
        }
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    ensure!(
        name.len() <= 255
            && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            && !(stem.len() == 4
                && stem.as_bytes()[3].is_ascii_digit()
                && (stem.starts_with("COM") || stem.starts_with("LPT"))),
        "unsupported output component"
    );
    Ok(name)
}

fn keys(names: &mut [String]) -> Result<String> {
    ensure!(names.len() <= 512, "too many keys");
    for key in names.iter() {
        label(key, 256)?;
    }
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    ensure!(
        names.windows(2).all(|pair| pair[0] != pair[1]),
        "duplicate key"
    );
    Ok(if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    })
}

/// Produces the local CLI JSON object and equivalent newline-terminated report.
/// Input service order comes from the caller's verified catalog observation.
pub fn preview(mut facts: Metadata) -> Result<(Value, String)> {
    label(&facts.version, 256)?;
    label(&facts.generated_at, 64)?;
    chrono::DateTime::parse_from_rfc3339(&facts.generated_at)?;
    for root in [&facts.services_root, &facts.workspace_root] {
        label(root, 4096)?;
        ensure!(Path::new(root).is_absolute(), "absolute roots required");
    }
    let count = facts.services.len();
    ensure!(count <= 256, "too many services");
    let (kind, scope) = match &facts.selected {
        Some(id) => {
            ensure!(count == 1 && *id == facts.services[0].id, "scope mismatch");
            ("service", format!("service {id}"))
        }
        None => ("baseline", "baseline".to_owned()),
    };
    let mut text = format!(
        "[service-lasso] diagnostics bundle preview\n- scope: {scope}\n- services: {count}\n- wouldWriteBundle: false\n- files: {}\n- redaction: [REDACTED]\n",
        1 + 2 * count
    );
    let mut files = vec![
        json!({"path":"manifest.json","sourcePath":null,"wouldWrite":true,
      "contents":["bundle metadata","runtime summary","service summaries","redaction rules"]}),
    ];
    let mut services = Vec::new();
    let mut names = HashSet::new();
    let mut size = 0;
    for s in &mut facts.services {
        let name = directory(&s.id)?;
        ensure!(
            names.insert(name.to_ascii_lowercase()),
            "ambiguous output path"
        );
        label(&s.root, 4096)?;
        let root = Path::new(&s.root);
        ensure!(
            root.parent() == Some(Path::new(&facts.services_root))
                && root.file_name().is_some()
                && !root
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir)),
            "expected direct service root"
        );
        let manifest = root.join("service.json");
        let env = keys(&mut s.env_keys)?;
        let global = keys(&mut s.globalenv_keys)?;
        let segments = ["service", "stdout", "stderr"]
            .into_iter()
            .zip(s.totals)
            .map(|(kind, total)| {
                let source = root
                    .join("logs")
                    .join("runtime")
                    .join(format!("{kind}.log"));
                ensure!(total < 1 << 53, "unsafe log count");
                Ok(json!({"type":kind,"sourcePath":source,
                "totalLines":total,"includedLines":total.min(40),"redaction":"pattern-redacted"}))
            })
            .collect::<Result<Vec<_>>>()?;
        let entries = [
            json!({"path":format!("services/{name}/summary.json"),"sourcePath":manifest,"wouldWrite":true,
            "contents":["service manifest metadata","state paths","lifecycle summary","health regression summary","update and recovery summaries"]}),
            json!({"path":format!("services/{name}/logs.json"),"sourcePath":null,"wouldWrite":true,
            "contents":["bounded redacted service/stdout/stderr log excerpts"]}),
        ];
        let row = json!({"serviceId":s.id,"manifestPath":manifest,"serviceRoot":s.root,"files":entries,
          "includedFields":["manifest.id","manifest.name","manifest.description","manifest.enabled","manifest.role",
            "manifest.version","manifest.dependencies","manifest.dependents","manifest.ports","manifest.urlKeys",
            "manifest.envKeys","manifest.globalenvKeys","manifest.broker","statePaths","lifecycle","healthRegression","updates","recovery","logs"],
          "logSegments":segments,"redactions":[
            {"surface":"manifest.env","action":"keys-only","keys":s.env_keys,"redacted":!s.env_keys.is_empty()},
            {"surface":"manifest.globalenv","action":"keys-only","keys":s.globalenv_keys,"redacted":!s.globalenv_keys.is_empty()},
            {"surface":"manifest.broker","action":"field-redacted","redacted":s.broker_present},
            {"surface":"lifecycle.runtime.command","action":"field-redacted","redacted":s.command_redacted},
            {"surface":"logs.lines","action":"pattern-redacted","redacted":s.totals.iter().any(|n|*n>0)}]});
        size += serde_json::to_vec(&row)?.len();
        ensure!(size <= 1024 * 1024, "preview size exceeded");
        services.push(row);
        files.extend(entries);
        writeln!(
            text,
            "- {}: files=2 logSegments=3\n  envKeys: {env}\n  globalenvKeys: {global}",
            s.id
        )?;
    }
    let data = json!({"action":"bundle-preview","previewVersion":1,"generatedAt":facts.generated_at,
       "mutated":false,"scope":{"kind":kind,"serviceId":facts.selected},
       "runtime":{"version":facts.version,"servicesRoot":facts.services_root,"workspaceRoot":facts.workspace_root,"serviceCount":count},
       "output":{"wouldWriteBundle":false,"files":files},"services":services,
       "redaction":{"value":"[REDACTED]","rules":[
            "manifest env/globalenv values are summarized by key only",
            "token/password/private-key/cookie/auth/credential fields are replaced",
            "common credential shapes in log excerpts are replaced"]}});
    ensure!(
        serde_json::to_vec(&data)?.len() <= 1024 * 1024,
        "preview size exceeded"
    );
    Ok((data, text))
}
