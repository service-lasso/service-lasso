//! Isolation metadata never grants capabilities. Like the reference runtime,
//! refuse every required protection until it can actually be enforced.
use anyhow::{Result, bail, ensure};
use serde_json::{Value as V, json};

pub fn status(policy: &V) -> Result<V> {
    let fields = policy
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("invalid isolation"))?;
    ensure!(
        fields
            .keys()
            .all(|k| matches!(k.as_str(), "mode" | "require" | "workspace" | "limits")),
        "unknown isolation field"
    );
    let mode = fields.get("mode").map_or(Some("direct"), V::as_str);
    ensure!(
        matches!(mode, Some("direct" | "compose-scripts")),
        "invalid isolation mode"
    );
    let require = fields.get("require").map_or(Some("none"), V::as_str);
    let mut workspace = Vec::new();
    if let Some(paths) = fields.get("workspace") {
        for item in paths
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("invalid workspace"))?
        {
            let path = item.as_str().unwrap_or_default().trim();
            ensure!(
                !path.is_empty()
                    && !path.starts_with(['/', '\\'])
                    && !path.contains('\0')
                    && path.as_bytes().get(1) != Some(&b':')
                    && !path.split(['/', '\\']).any(|p| p == ".."),
                "invalid isolation workspace"
            );
            workspace.push(path);
        }
    }
    let mut result = json!({"declaredMode":mode,"effectiveMode":mode,"require":require,"workspace":workspace,"limitsEnforced":false,"startBlocked":require!=Some("none")});
    let mut reasons = vec![];
    if let Some(value) = fields.get("limits") {
        let limits = value
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("invalid isolation limits"))?;
        for (key, n) in limits {
            let max = match key.as_str() {
                "cpuPercent" => 100,
                "memoryMb" | "pids" => 9_007_199_254_740_991,
                _ => bail!("unknown isolation limit"),
            };
            ensure!(
                n.as_u64().is_some_and(|x| (1..=max).contains(&x)),
                "invalid isolation limit"
            );
        }
        result["limits"] = value.clone();
        if !limits.is_empty() {
            reasons.push("limits_not_applied");
        }
    }
    let block = match require {
        Some("none") => None,
        Some("limits") if reasons.is_empty() => {
            Some("isolation.require is limits but isolation.limits is empty")
        }
        Some("limits") => Some(
            "CPU/memory/pid limits are declared but Core does not apply cgroup or Job caps yet",
        ),
        Some("dedicated-user") => {
            reasons.push("dedicated_user_unavailable");
            Some("dedicated service-user launch is not implemented")
        }
        Some("hardened") => {
            reasons.push("hardening_unavailable");
            Some("namespace/Landlock/capability hardening is not implemented")
        }
        _ => bail!("invalid isolation requirement"),
    };
    if let Some(reason) = block {
        result["startBlockedReason"] = json!(reason);
    }
    result["degradeReasons"] = json!(reasons);
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_or_unrecognized_policy() {
        for policy in [
            json!(null),
            json!({"mode":"container"}),
            json!({"mode":null}),
            json!({"require":"optional"}),
            json!({"secret":"private"}),
            json!({"workspace":"root"}),
            json!({"workspace":["a\\..\\b"]}),
            json!({"workspace":["C:\\a"]}),
            json!({"workspace":["/tmp"]}),
            json!({"workspace":[true]}),
            json!({"limits":null}),
            json!({"limits":{"cpuPercent":101}}),
            json!({"limits":{"pids":0}}),
            json!({"limits":{"memoryMb":1.5}}),
            json!({"limits":{"swap":2}}),
        ] {
            assert!(status(&policy).is_err());
        }
    }
}
