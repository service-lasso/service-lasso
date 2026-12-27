//! Public operator requests keep the Admin binding throughout. They cannot
//! inherit an MCP profile, override policy, or supply a download source.
use super::*;
use lasso_api::Role;

pub(super) fn lifecycle(rt: &Runtime, q: &Query, id: &str) -> V {
    let mut result = availability(q, id);
    for group in ["capabilities", "mutationBindings"] {
        for row in result[group].as_array_mut().unwrap() {
            let Some(action) = row
                .get("actionId")
                .or_else(|| row.get("id"))
                .and_then(V::as_str)
                .and_then(release_action)
            else {
                continue;
            };
            if q.role == Role::Admin && rt.release_plan(id, action).is_ok() {
                row["availability"] = available();
                if group == "mutationBindings" {
                    row["expectedRevision"] = json!(q.digest);
                }
            }
        }
    }
    result
}

pub(super) fn form(rt: &Runtime, q: &Query, id: &str) -> V {
    let state = rt.release_status(id).unwrap_or_default();
    let policy = &rt.inventory.services[id]["updates"];
    let tag = state["downloadedCandidate"]["tag"].as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 128
            && !s.chars().any(|c| {
                c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
    });
    let grant = tag.filter(|_| q.role == Role::Admin && rt.staged_release_valid(id).is_ok());
    let revision = grant.map(|candidate| {
        format!(
            "update-install-{:x}",
            Sha256::digest(
                json!([id, q.digest, q.revision, q.epoch, candidate, state]).to_string()
            )
        )
    });
    let availability = if grant.is_some() {
        available()
    } else if tag.is_some() && q.role != Role::Admin {
        json!({"supported":true,"available":false,"reasonCode":"permission_denied"})
    } else {
        json!({"supported":true,"available":false,"reasonCode":"dependency_blocked"})
    };
    json!({"serviceId":id,"definitionRevision":q.digest,"mode":policy["mode"].as_str().unwrap_or("disabled"),
        "runningService":policy["runningService"].as_str().unwrap_or("require-stopped"),"candidateId":grant,
        "checkStatus":state["lastCheck"]["status"].as_str().unwrap_or("not_checked"),"availability":availability,"expectedRevision":revision})
}

impl Operations {
    pub(super) fn public_update(
        &mut self,
        rt: &Runtime,
        q: &Query,
        id: &str,
        action: ReleaseAction,
    ) -> Result<Reply> {
        let b = &q.body;
        if b.as_object().is_none_or(|o| {
            o.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "actionId" | "definitionRevision" | "expectedRevision" | "input"
                )
            }) || !o.contains_key("definitionRevision")
                || !o.contains_key("expectedRevision")
        }) {
            return Ok(reject(400, "invalid_request"));
        }
        let (effect, expected) = match action {
            ReleaseAction::Install => {
                let grant = form(rt, q, id);
                if b["input"]
                    .as_object()
                    .is_none_or(|o| o.len() != 1 || !o.get("candidateId").is_some_and(V::is_string))
                {
                    return Ok(reject(400, "invalid_request"));
                }
                if grant["candidateId"] != b["input"]["candidateId"] {
                    return Ok(reject(409, "revision_conflict"));
                }
                ("install_update", grant["expectedRevision"].clone())
            }
            ReleaseAction::Check | ReleaseAction::Download => {
                if b.get("input").is_some_and(|v| *v != json!({})) {
                    return Ok(reject(400, "invalid_request"));
                }
                (
                    if action == ReleaseAction::Check {
                        "check_update"
                    } else {
                        "download_update"
                    },
                    json!(q.digest),
                )
            }
        };
        if b["definitionRevision"] != q.digest || b["expectedRevision"] != expected {
            return Ok(reject(409, "revision_conflict"));
        }
        if rt.release_plan(id, action).is_err() {
            return Ok(reject(409, "dependency_blocked"));
        }
        if self.plans.len() >= 64 {
            return Ok(reject(429, "preview_limit"));
        }
        let expires = stamp(120);
        let plan = nonce()?;
        let confirmation = if action == ReleaseAction::Check {
            json!({"required":false,"id":null,"phraseKey":null,"expiresAt":null})
        } else {
            let name = b["actionId"].as_str().unwrap().replace('_', "-");
            json!({"required":true,"id":nonce()?,"phraseKey":format!("confirm {name} {}",nonce()?),"expiresAt":expires})
        };
        let preview = json!({"planId":plan,"serviceId":id,"actionId":b["actionId"],"definitionRevision":q.digest,"expectedRevision":expected,
            "generation":q.revision.to_string(),"modelEpoch":q.epoch.to_string(),"targets":[id],"effects":[effect],"availability":available(),"confirmation":confirmation,"expiresAt":expires});
        self.plans.insert(
            plan,
            Plan {
                queue: None,
                patch: None,
                command: None,
                force: false,
                setup: None,
                deadline: Instant::now() + Duration::from_secs(120),
                binding: q.binding.clone(),
                revision: q.revision,
                epoch: q.epoch,
                preview: preview.clone(),
            },
        );
        Ok(envelope(q, preview))
    }
}
