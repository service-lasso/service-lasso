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
    let aliases = aliases(manifest)?;
    let mut frame = BTreeMap::new();
    for command in aliases.values() {
        let (selector, path) = if *command {
            ("SERVICE_ARTIFACT_COMMAND", &receipt.command)
        } else {
            ("SERVICE_ARTIFACT_ROOT", &receipt.root)
        };
        let value = path.to_str().context("non-Unicode provider path")?;
        ensure!(
            path.is_absolute() && !value.contains("${") && value.len() <= 32768,
            "invalid verified provider path"
        );
        frame.insert(selector.to_owned(), value.to_owned());
    }
    let exports = crate::provider_exports::compile(manifest, &frame)?.into_values();
    // Validate the complete destination before inserting any selected alias.
    // A later collision must not leave a partially bound private frame.
    for key in exports.keys() {
        ensure!(
            !environment
                .keys()
                .any(|existing| existing.eq_ignore_ascii_case(key)),
            "ambiguous provider alias"
        );
    }
    environment.extend(
        exports
            .into_iter()
            .map(|(key, value)| (key, Value::String(value))),
    );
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

    fn verified_fixture() -> (Value, lasso_catalog::Receipt, tempfile::TempDir) {
        let root = tempfile::tempdir().unwrap();
        let manifest = json!({"id":"@node","version":"1","role":"provider","globalenv":{
            "NODE":"${SERVICE_ARTIFACT_COMMAND}","NODE_HOME":"${SERVICE_ARTIFACT_ROOT}"},
            "artifact":{"kind":"archive","source":{"type":"github-release","repo":"example/runtime","tag":"v1"},
            "platforms":{"default":{"command":"fixture","archiveType":"zip","assetName":"fixture.zip","sha256":"a".repeat(64)}}}});
        let receipt = lasso_catalog::Receipt {
            selection: lasso_catalog::resolve(&manifest, &lasso_catalog::Host::current()).unwrap(),
            sha256: "a".repeat(64),
            size: 1,
            root: root.path().to_path_buf(),
            command: root.path().join("fixture"),
            args: vec![],
            reused: true,
            files: [("fixture".into(), "a".repeat(64))].into(),
        };
        (manifest, receipt, root)
    }

    #[test]
    fn selected_binding_is_atomic_and_refuses_unverified_or_unsafe_frames() {
        let (manifest, mut receipt, _root) = verified_fixture();
        let initial = serde_json::Map::from_iter([("node_home".into(), json!("unchanged"))]);
        let mut destination = initial.clone();
        assert!(bind_aliases(&manifest, &receipt, &mut destination).is_err());
        assert_eq!(destination, initial);
        for fault in 0..5 {
            let (_, valid, _root) = verified_fixture();
            receipt = valid;
            match fault {
                0 => receipt.reused = false,
                1 => receipt.selection.service_id = "@python".into(),
                2 => receipt.command = "relative/fixture".into(),
                3 => receipt.root = receipt.root.join("${UNRESOLVED}"),
                _ => receipt.command = receipt.root.join("invalid\0fixture"),
            }
            let mut destination = serde_json::Map::from_iter([("EXPLICIT".into(), json!("kept"))]);
            let before = destination.clone();
            assert!(bind_aliases(&manifest, &receipt, &mut destination).is_err());
            assert_eq!(destination, before);
        }
    }

    #[test]
    fn selected_aliases_only_use_receipt_paths_and_preserve_explicit_destination() {
        let (manifest, receipt, _root) = verified_fixture();
        let mut destination = serde_json::Map::from_iter([("EXPLICIT".into(), json!("kept"))]);
        bind_aliases(&manifest, &receipt, &mut destination).unwrap();
        assert_eq!(destination["NODE"], receipt.command.to_str().unwrap());
        assert_eq!(destination["NODE_HOME"], receipt.root.to_str().unwrap());
        assert_eq!(destination["EXPLICIT"], "kept");
        assert_eq!(destination.len(), 3);
        let mut changed = manifest.clone();
        changed["globalenv"]["PATH"] = json!("${SERVICE_ARTIFACT_ROOT}");
        let before = destination.clone();
        assert!(bind_aliases(&changed, &receipt, &mut destination).is_err());
        assert_eq!(destination, before);
        let mut changed = manifest;
        changed["broker"] = json!({});
        let mut empty = serde_json::Map::new();
        assert!(bind_aliases(&changed, &receipt, &mut empty).is_err());
        assert!(empty.is_empty());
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
