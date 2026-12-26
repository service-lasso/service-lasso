//! Conditional operator preferences share the direct Admin ledger and owner.
use super::*;
fn coordinates(value: &V) -> Option<V> {
    if value.is_null() {
        return Some(V::Null);
    }
    if value.as_object()?.len() != 2 {
        return None;
    }
    let axis = |k: &str| {
        let n = value[k].as_f64()?;
        (n.fract() == 0. && n.abs() <= 100000.).then_some(n as i64)
    };
    Some(json!({"x":axis("x")?,"y":axis("y")?}))
}
impl Runtime {
    pub fn operator_metadata(&mut self, id: &str, patch: Option<&V>) -> Result<(u16, V)> {
        ensure!(!self.blocked, "unavailable");
        self.validate_current()?;
        if !self.inventory.services.contains_key(id) {
            return Ok((404, json!({"error":"unknown_service"})));
        }
        let ledger = self.metadata_ledger()?;
        let meta = ledger.services.get(id).cloned().unwrap_or_else(defaults);
        let position = coordinates(&meta["dependencyGraphPosition"])
            .ok_or_else(|| anyhow::anyhow!("unrepresentable legacy coordinates"))?;
        let encoded =
            serde_json::to_vec(&(&self.workspace_root, id, ledger.stamps.get(id), &meta))?;
        let revision = format!("meta-{:x}", Sha256::digest(encoded));
        if let Some(body) = patch {
            let bad = || Ok((400, json!({"error":"invalid_request"})));
            let Some(fields) = body.as_object() else {
                return bad();
            };
            if !fields
                .keys()
                .all(|k| matches!(k.as_str(), "favorite" | "position" | "expectedRevision"))
                || !body["expectedRevision"].is_string()
                || !(fields.contains_key("favorite") || fields.contains_key("position"))
                || fields.get("favorite").is_some_and(|v| !v.is_boolean())
            {
                return bad();
            }
            let Some(next) = coordinates(&body["position"]) else {
                return bad();
            };
            if body["expectedRevision"] != revision {
                return Ok((409, json!({"error":"revision_conflict"})));
            }
            let mut edit = json!({});
            if let Some(fav) = fields.get("favorite")
                && fav != &meta["favorite"]
            {
                edit["favorite"] = fav.clone();
            }
            if fields.contains_key("position") && next != position {
                edit["dependencyGraphPosition"] = next;
            }
            if edit != json!({}) {
                let result = self.patch_metadata(self.revision, id, &edit, None)?;
                if result.0 != 200 {
                    return Ok(result);
                }
                return self.operator_metadata(id, None);
            }
        }
        Ok((
            200,
            json!({"serviceId":id,"sourceRevision":revision,"favorite":meta["favorite"],"position":position,"availability":{"supported":true,"available":true,"reasonCode":null}}),
        ))
    }
}
