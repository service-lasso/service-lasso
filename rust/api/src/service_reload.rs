//! Service-level reload is an admitted command on a particular live owner.
//! It never invokes a fleet reload, restart, or an arbitrary action name.
use super::*;
pub(in super::super) const ACTION: &str = "service_reload";
pub(in super::super) fn command(action: &V) -> bool {
    action == ACTION || action == "declared_action_run"
}
pub(super) fn input(params: &V) -> CommandInput<'_> {
    CommandInput {
        origin: CommandOrigin::Reload,
        ..super::input(params)
    }
}
pub(in super::super) fn admitted(
    rt: &mut Runtime,
    id: &str,
) -> std::result::Result<String, &'static str> {
    if rt
        .inventory
        .services
        .get(id)
        .and_then(|m| m["actions"].get("reload"))
        .is_none()
    {
        return Err("reload_action_not_declared");
    }
    rt.reload_owner(id).map_err(|_| "service_not_running")?;
    rt.command_action_binding(id, "reload", input(&json!({})))
        .map_err(|_| "source_unavailable")
}
pub(super) fn grants(rt: &mut Runtime, q: &Query, id: &str) -> Reply {
    let mut data = super::super::operator_updates::lifecycle(rt, q, id);
    let grant = admitted(rt, id);
    let state = match &grant {
        Ok(_) => available(),
        Err(_) => json!({"supported":true,"available":false,"reasonCode":"dependency_blocked"}),
    };
    for (list, field) in [("capabilities", "id"), ("mutationBindings", "actionId")] {
        for row in data[list].as_array_mut().unwrap() {
            if row[field] == ACTION {
                row["availability"] = state.clone();
                if field == "actionId" {
                    row["expectedRevision"] = json!(grant.is_ok().then_some(&q.digest));
                }
            }
        }
    }
    envelope(q, data)
}
impl Operations {
    pub(super) fn preview_reload(
        &mut self,
        rt: &mut Runtime,
        q: &Query,
        id: &str,
    ) -> Result<Reply> {
        let b = &q.body;
        if b.as_object().is_none_or(|o| o.len() != 4)
            || b["input"] != json!({})
            || !b["expectedRevision"].is_string()
            || !b["definitionRevision"].is_string()
        {
            return Ok(reject(400, "invalid_request"));
        }
        let Ok(bound) = admitted(rt, id) else {
            return Ok(reject(409, "dependency_blocked"));
        };
        if b["expectedRevision"] != q.digest || b["definitionRevision"] != q.digest {
            return Ok(reject(409, "binding_stale"));
        }
        let plan = format!("selected-reload-{}", nonce()?);
        let expires = stamp(120);
        let preview = json!({"serviceId":id,"actionId":ACTION,"definitionRevision":q.digest,"expectedRevision":q.digest,"generation":q.revision.to_string(),"modelEpoch":q.epoch.to_string(),"planId":plan,"targets":[id],"effects":["reload_runtime"],"availability":available(),"confirmation":{"required":true,"id":nonce()?,"phraseKey":format!("confirm service-reload {}",nonce()?),"expiresAt":expires},"expiresAt":expires});
        self.plans.insert(
            plan,
            Plan {
                setup: None,
                force: false,
                patch: None,
                queue: None,
                command: Some(("reload".into(), bound)),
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
