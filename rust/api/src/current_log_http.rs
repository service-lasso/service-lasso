use super::*;
use lasso_api::current_logs::{INFO, parse, policy};

pub(super) fn respond(rt: &mut Runtime, q: &Query, d: &Decision, target: &str) -> Result<(u16, V)> {
    let expected = policy(q);
    if d.effect.is_some() || expected.status != d.status || expected.result != d.result {
        return Ok((503, json!({"error":"policy_unavailable"})));
    }
    if d.status != 200 {
        return Ok((expected.status, expected.result));
    }
    let Some(mut sel) = parse(target).filter(|s| s.path == q.target) else {
        return Ok((400, json!({"error":"invalid_request"})));
    };
    if !rt.inventory.services.contains_key(&sel.service) {
        sel.service = format!("@{}", sel.service);
    }
    let id = &sel.service;
    if !rt.inventory.services.contains_key(id) {
        return Ok((404, json!({"error":"unknown_service"})));
    }
    let stdin = if sel.path == INFO {
        rt.stdin_capability(id)?
    } else {
        V::Null
    };
    let window = if rt.running(id) {
        rt.private_output(id)?.output
    } else {
        None
    };
    Ok(sel.project(
        window.as_ref(),
        &rt.inventory.root.join(id).to_string_lossy(),
        rt.workspace_root().to_str(),
        stdin,
    ))
}
