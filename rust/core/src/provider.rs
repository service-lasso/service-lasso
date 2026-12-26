//! Explicit provider selection; no PATH search, implicit installation or chains.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::BTreeMap;

pub fn selected<'a>(
    service: &'a Value,
    inventory: &'a BTreeMap<String, Value>,
) -> Result<Option<(&'a str, &'a Value)>> {
    let Some(value) = service.get("execservice") else {
        return Ok(None);
    };
    let id = value.as_str().context("invalid provider identity")?;
    ensure!(
        matches!(id, "@node" | "@python" | "@java"),
        "unsupported provider service"
    );
    let provider = inventory.get(id).context("unknown provider service")?;
    ensure!(
        provider["role"] == "provider" && provider["enabled"] != false,
        "ineligible provider service"
    );
    ensure!(
        provider.get("execservice").is_none(),
        "provider chains unsupported"
    );
    Ok(Some((id, provider)))
}

/// The catalog's runtime aliases are local to a selected execservice. Never
/// interpret provider declarations as a general environment or path template.
pub(crate) fn aliases(manifest: &Value) -> Result<BTreeMap<String, bool>> {
    let mut result = BTreeMap::new();
    let Some(exports) = manifest.get("globalenv") else {
        return Ok(result);
    };
    ensure!(
        manifest["role"] == "provider"
            && manifest["artifact"].is_object()
            && manifest.get("execservice").is_none(),
        "unsupported export source"
    );
    let exports = exports.as_object().context("invalid runtime aliases")?;
    ensure!(
        !exports.is_empty() && exports.len() <= 3,
        "invalid runtime alias count"
    );
    for (key, value) in exports {
        let command = match (manifest["id"].as_str(), key.as_str()) {
            (Some("@node"), "NODE") | (Some("@java"), "JAVA") | (Some("@python"), "PYTHON") => true,
            (Some("@node"), "NODE_HOME")
            | (Some("@java"), "JAVA_HOME")
            | (Some("@python"), "PYTHON_HOME" | "PYTHONPATH") => false,
            _ => anyhow::bail!("unsupported runtime alias"),
        };
        let selector = if command {
            "${SERVICE_ARTIFACT_COMMAND}"
        } else {
            "${SERVICE_ARTIFACT_ROOT}"
        };
        ensure!(value == selector, "invalid runtime alias binding");
        result.insert(key.clone(), command);
    }
    Ok(result)
}

pub(crate) fn bind_aliases(
    manifest: &Value,
    receipt: &lasso_catalog::Receipt,
    environment: &mut serde_json::Map<String, Value>,
) -> Result<()> {
    ensure!(
        receipt.reused && receipt.selection.service_id == manifest["id"],
        "provider identity changed"
    );
    for (key, command) in aliases(manifest)? {
        let path = if command {
            &receipt.command
        } else {
            &receipt.root
        };
        let value = path.to_str().context("non-Unicode provider path")?;
        ensure!(
            path.is_absolute() && !value.contains("${") && value.len() <= 32768,
            "invalid verified provider path"
        );
        ensure!(
            !environment
                .keys()
                .any(|existing| existing.eq_ignore_ascii_case(&key)),
            "ambiguous provider alias"
        );
        environment.insert(key, Value::String(value.to_owned()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn explicit_supported_provider_only() {
        let mut inventory = BTreeMap::new();
        inventory.insert("@node".into(), json!({"role":"provider"}));
        assert!(selected(&json!({}), &inventory).unwrap().is_none());
        assert!(
            selected(&json!({"execservice":"@node"}), &inventory)
                .unwrap()
                .is_some()
        );
        for id in ["node", "@python", "@unknown", ""] {
            assert!(selected(&json!({"execservice":id}), &inventory).is_err());
        }
        inventory.get_mut("@node").unwrap()["execservice"] = json!("@python");
        assert!(selected(&json!({"execservice":"@node"}), &inventory).is_err());
    }

    #[test]
    fn aliases_refuse_untrusted_or_ambiguous_inputs() {
        let mut provider = json!({"id":"@node","role":"provider","artifact":{}});
        for aliases in [
            json!({"PATH":"${SERVICE_ARTIFACT_ROOT}"}),
            json!({"JAVA":"${SERVICE_ARTIFACT_COMMAND}"}),
            json!({"NODE":"${SERVICE_ARTIFACT_ROOT}"}),
            json!({"NODE":"${SERVICE_ARTIFACT_COMMAND}/other"}),
            json!({"NODE":"${SECRET}"}),
            json!({"NODE_HOME":123}),
            json!({}),
        ] {
            provider["globalenv"] = aliases;
            assert!(super::aliases(&provider).is_err());
        }
        provider["globalenv"] = json!({"NODE":"${SERVICE_ARTIFACT_COMMAND}"});
        assert!(super::aliases(&provider).is_ok());
        provider["role"] = json!("service");
        assert!(super::aliases(&provider).is_err());
    }
}
