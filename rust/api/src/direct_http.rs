use super::*;
use lasso_api::direct::{Route, policy, route};

pub(super) fn respond(rt: &mut Runtime, q: &Query, d: &Decision, body: &V) -> Result<(u16, V)> {
    let expected = policy(q);
    if d.effect.is_some() || expected.status != d.status || expected.result != d.result {
        return Ok((503, json!({"error":"policy_unavailable"})));
    }
    if d.status != 200 {
        return Ok((expected.status, expected.result));
    }
    let missing = (404, json!({"error":"unknown_service"}));
    match route(&q.method, &q.target) {
        Some(Route::Info(mut id, kind)) => {
            if !rt.inventory.services.contains_key(&id) {
                id = format!("@{id}");
            }
            if !rt.inventory.services.contains_key(&id) {
                return Ok(missing);
            }
            let channel = rt.stdin_capability(&id)?;
            // No file-backed log reader is advertised for in-memory custody.
            Ok((
                200,
                json!({"serviceId":id,"type":kind,"path":"","available":false,
                "availableTypes":[],"sources":[],"stdin":channel,"capabilities":{"stdin":channel}}),
            ))
        }
        Some(Route::Write(id)) => {
            if !rt.inventory.services.contains_key(&id) {
                return Ok(missing);
            }
            let Some(input) = body["input"].as_str().filter(|s| {
                lasso_process::valid_direct_input(s)
                    && body.get("stream").is_none_or(|v| v == "stdin")
            }) else {
                return Ok((400, json!({"error":"invalid_body"})));
            };
            match rt.send_direct(&id, input, q.revision, &q.request_id)? {
                Some(audit) => Ok((
                    200,
                    json!({"serviceId":id,"accepted":true,"auditId":audit,"message":"Input accepted by runtime stdin."}),
                )),
                None => Ok((409, json!({"error":"stdin_unavailable"}))),
            }
        }
        _ => Ok((400, json!({"error":"invalid_request"}))),
    }
}
