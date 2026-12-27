//! Previous current files only, independent of live ring and archive coverage.
use super::*;
use lasso_state::RuntimeLogs;

pub(super) struct Previous {
    index: usize,
    source: RuntimeLogs,
    rows: V,
}
impl Previous {
    fn capture(rt: &Runtime, index: usize, id: &str, budget: &mut usize) -> Option<Self> {
        if rt.running(id) {
            return None;
        }
        let source = RuntimeLogs::capture_bounded(
            &rt.inventory.root,
            id,
            rt.inventory.services.get(id)?,
            budget,
        )
        .ok()?;
        let service = rt.inventory.root.join(id);
        let root = service.to_str()?;
        let workspace = rt.workspace_root().to_str()?;
        let mut rows = Vec::new();
        for (kind, text) in ["service", "stdout", "stderr"]
            .into_iter()
            .zip(source.verified().ok()?)
        {
            let Some(text) = text else {
                continue;
            };
            let projected = excerpt(text).ok()?;
            let lines = projected
                .lines
                .iter()
                .map(|line| lasso_operator_logs::redact_line(line, root, Some(workspace)).0)
                .collect::<Vec<_>>();
            rows.push(
                json!({"type":kind,"path":null,"totalLines":projected.total_lines,"lines":lines}),
            );
        }
        let rows = V::Array(rows);
        if serde_json::to_vec(&rows).ok()?.len() > 64 * 1024 {
            return None;
        }
        Some(Self {
            index,
            source,
            rows,
        })
    }
}

// Bound the whole request, including absent and rejected sources. A selected
// service remains independently addressable on larger catalogs.
pub(super) fn capture(rt: &Runtime, ids: &[String]) -> Vec<Previous> {
    let mut budget = 8 * 1024 * 1024;
    ids.iter()
        .enumerate()
        .filter_map(|(i, id)| Previous::capture(rt, i, id, &mut budget))
        .take(8)
        .collect()
}

pub(super) fn apply(mut result: V, held: Vec<Previous>) -> Result<V> {
    for Previous {
        index,
        source,
        rows,
    } in held
    {
        if source.verified().is_err() || !result["services"][index]["logs"].is_null() {
            continue;
        }
        let mut candidate = result.clone();
        candidate["services"][index]["logs"] = rows;
        candidate["services"][index]["logSource"] = json!("previous-runtime");
        if serde_json::to_vec(&candidate)?.len() <= 256 * 1024 {
            result = candidate;
        }
    }
    Ok(result)
}
