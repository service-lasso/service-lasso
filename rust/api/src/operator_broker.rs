//! Broker inventory is independent from lifecycle status and secret resolution.
use super::*;
use lasso_broker::Metadata;
fn rows(rt: &Runtime, inventory: &[Metadata]) -> Option<Vec<V>> {
    let refs = inventory.iter().map(|m| m.reference.as_str()).collect();
    let consumers = rt.broker_consumers(&refs)?;
    let mut rows = Vec::with_capacity(inventory.len());
    let mut size = 0;
    for m in inventory {
        let name = &m.reference;
        let namespace = name.rsplit_once('/').map_or(name.as_str(), |(s, _)| s);
        let ids = consumers.get(name).cloned().unwrap_or_default();
        let v = json!({"rowId":name,"ref":name,"namespace":namespace,"provider":m.provider,"status":m.status,"serviceIds":ids});
        let bytes = serde_json::to_vec(&v).ok()?.len();
        size += bytes;
        if bytes > 8192 || size > 4194304 {
            return None;
        }
        rows.push(v);
    }
    rows.sort_by(|a, b| {
        lasso_engine_prototype::locale(a["ref"].as_str().unwrap(), b["ref"].as_str().unwrap())
    });
    Some(rows)
}
impl Operations {
    pub fn broker_rows(
        &mut self,
        rt: &Runtime,
        q: &Query,
        inventory: Option<&[Metadata]>,
    ) -> Result<Reply> {
        if q.role != lasso_api::Role::Admin {
            return Ok(reject(403, "permission_denied"));
        }
        if !q.services.iter().any(|s| s["id"] == "@secretsbroker") {
            return Ok(reject(503, "broker_unavailable"));
        }
        let result = self.pages.page(q, || rows(rt, inventory?))?;
        Ok(if inventory.is_none() && result.0 == 503 {
            (102, json!({"brokerInventory":true}))
        } else {
            result
        })
    }
}
