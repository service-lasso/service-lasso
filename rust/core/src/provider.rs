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
}
