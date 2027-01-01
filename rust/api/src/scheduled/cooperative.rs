use super::*;
use lasso_native::runtime::{
    CommandInput, CommandOrigin,
    commands::{Coverage, Outcome},
};
use lasso_workflows::automation::{Binding, Claim, CooperativeExecutor, Observation, StoredInput};

fn key(run: &Run, task: usize, attempt: u8) -> String {
    format!(
        "{:x}",
        Sha256::digest(
            serde_json::to_vec(&(
                "workflow-claim-v3",
                run.binding(),
                &run.key,
                &run.id,
                &run.action_id,
                &run.service,
                run.due_at_ms,
                task,
                attempt
            ))
            .unwrap()
        )
    )
}
fn input<'a>(service: &'a V, params: &'a V, direct: bool) -> CommandInput<'a> {
    CommandInput {
        params,
        inline: None,
        reference_id: None,
        confirmed: true,
        origin: if direct {
            CommandOrigin::DeclaredSchedule {
                workflow: service["workflowId"].as_str().unwrap_or(""),
                schedule: service["scheduleId"].as_str().unwrap_or(""),
                due_ms: None,
            }
        } else if service["source"] == "manual" {
            CommandOrigin::Manual
        } else {
            CommandOrigin::Schedule
        },
    }
}
fn check(rt: &Runtime, s: &V, p: &PlannedAction, direct: bool) -> lasso_workflows::Result<()> {
    let action = &s["manifest"]["actions"][&p.action_id];
    let invalid = || denied("unsupported_action");
    if p.steps.is_empty() {
        let id = s["manifest"]["id"].as_str().ok_or_else(invalid)?;
        rt.command_action_binding(id, &p.action_id, input(s, &p.parameters, direct))
            .map_err(|_| invalid())?;
    } else if action["mode"] != "workflow"
        || action.as_object().is_none_or(|m| {
            m.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "label"
                        | "description"
                        | "mode"
                        | "steps"
                        | "manualOnly"
                        | "requiresConfirmation"
                        | "permissions"
                        | "schedules"
                )
            })
        })
        || action.get("permissions").is_some_and(|p| p != &json!([]))
        || action
            .get("manualOnly")
            .is_some_and(|v| !v.is_boolean() || *v == true && s["source"] != "manual")
        || action
            .get("requiresConfirmation")
            .is_some_and(|v| !v.is_boolean())
    {
        return Err(invalid());
    }
    Ok(())
}
fn tree(rt: &Runtime, s: &V, p: &PlannedAction, direct: bool) -> lasso_workflows::Result<()> {
    check(rt, s, p, direct)?;
    for child in &p.steps {
        tree(rt, s, &child.action, false)?;
    }
    Ok(())
}
impl Scheduled {
    /// Return an already admitted matching run without mutating either journal.
    pub fn cooperative_replay(
        &self,
        rt: &Runtime,
        q: &Query,
        key: Option<&str>,
        body: &V,
    ) -> Option<String> {
        if q.role != Role::Admin
            || q.method != "POST"
            || body["confirm"] != true
            || body
                .as_object()?
                .keys()
                .any(|k| !matches!(k.as_str(), "confirm" | "params" | "scheduleId"))
        {
            return None;
        }
        let key = key?;
        let segments: Vec<_> = q
            .target
            .strip_prefix("/api/native/v3/workflows/")?
            .split('/')
            .collect();
        let ["services", raw, "actions", action, "runs"] = segments.as_slice() else {
            return None;
        };
        let id = raw.replace("%40", "@");
        let manifest = rt.inventory.services.get(&id)?;
        let owner = format!("{:x}", Sha256::digest(q.binding.as_bytes()));
        let family = if let Some(schedule) = body.get("scheduleId") {
            let schedule = schedule.as_str().filter(|v| identifier(v))?;
            format!(
                "{:x}",
                Sha256::digest(
                    serde_json::to_vec(&("coop-family", &owner, &id, action, &json!(schedule)))
                        .ok()?
                )
            )
        } else {
            key.to_owned()
        };
        self.engine
            .runs()
            .iter()
            .find(|run| {
                run.is_family_root()
                    && run.key == family
                    && run.binding().is_some_and(|b| {
                        b.owner == owner
                            && (b.stored.is_none()
                                || b.stored.as_ref().is_some_and(|v| v.reference.is_none()))
                    })
                    && run.action_id == *action
                    && run.service["manifest"] == *manifest
                    && run.service["ownerBinding"] == q.binding
                    && run.service["scheduleId"]
                        == body.get("scheduleId").cloned().unwrap_or(V::Null)
                    && run.parameters == body.get("params").cloned().unwrap_or_else(|| json!({}))
            })
            .map(|r| r.id.clone())
    }
    pub fn coverage(&self) -> Result<Coverage> {
        Self::coverage_for(&self.engine)
    }
    pub fn inspect_settled(
        directory: &std::path::Path,
        snapshot: &lasso_state::Snapshot,
    ) -> Result<()> {
        Engine::inspect_with(directory, |engine| {
            lasso_native::runtime::commands::inspect_settled(snapshot, &Self::coverage_for(engine)?)
        })
        .map_err(|_| anyhow::anyhow!("workflow journal refused"))?
    }
    pub(super) fn coverage_for(engine: &Engine) -> Result<Coverage> {
        let mut coverage = Coverage {
            epoch: engine.cooperative_epoch().map(String::from),
            ..Default::default()
        };
        for run in engine.runs().iter().filter(|r| r.binding().is_some()) {
            for (task, t) in run.tasks.iter().enumerate() {
                for attempt in 1..=t.attempts {
                    coverage.claims.insert(key(run, task, attempt));
                }
            }
        }
        coverage.evidence = engine
            .coverage_floors()
            .map_err(|e| anyhow::anyhow!("{}", e.code))?;
        Ok(coverage)
    }
    pub fn cooperative(
        &mut self,
        rt: &mut Runtime,
        q: &Query,
        key: Option<&str>,
        body: &V,
    ) -> (u16, V) {
        let Some(path) = q.target.strip_prefix("/api/native/v3/workflows/") else {
            return failure("unknown_route");
        };
        if q.role != Role::Admin {
            return (403, json!({"error":"permission_denied"}));
        }
        let owner = format!("{:x}", Sha256::digest(q.binding.as_bytes()));
        let parts: Vec<_> = path.split('/').collect();
        if let [run] | [run, "cancel"] = parts.as_slice() {
            let Some(r) = self
                .engine
                .runs()
                .iter()
                .find(|r| r.id == *run && r.binding().is_some_and(|b| b.owner == owner))
            else {
                return (404, json!({"error":"unknown_run"}));
            };
            if q.method == "GET" && parts.len() == 1 {
                return (200, view(r));
            }
            if q.method == "POST"
                && parts.len() == 2
                && body == &json!({"confirm":true})
                && self.engine.cancel(run).is_ok()
            {
                return (202, json!({"runId":run,"cancelRequested":true}));
            }
            return failure("invalid_request");
        }
        let ["services", id, "actions", action, "runs"] = parts.as_slice() else {
            return failure("unknown_route");
        };
        let id = id.replace("%40", "@");
        let Some(manifest) = rt.inventory.services.get(&id) else {
            return failure("unknown_service");
        };
        let Some(key) = key else {
            return failure("idempotency_key_required");
        };
        if q.method != "POST"
            || !identifier(action)
            || !matches!(
                manifest["actions"][*action]["mode"].as_str(),
                Some("workflow" | "command")
            )
            || (manifest["actions"][*action]["mode"] == "command"
                && body.get("scheduleId").is_none())
            || body["confirm"] != true
            || body.as_object().is_none_or(|m| {
                m.keys()
                    .any(|k| !matches!(k.as_str(), "confirm" | "params" | "scheduleId"))
            })
            || body
                .get("scheduleId")
                .is_some_and(|v| !v.as_str().is_some_and(identifier))
        {
            return failure("invalid_workflow");
        }
        let schedule = body.get("scheduleId").is_some();
        let mut declaration = body.clone();
        if let Some(name) = body["scheduleId"].as_str() {
            declaration["workflowId"] = json!(format!("{id}.{action}.{name}"));
        }
        let service = json!({"workflowId":declaration["workflowId"],"manifest":manifest,"ownerBinding":q.binding,"source":if schedule{"scheduler"}else{"manual"},"scheduleId":body["scheduleId"]});
        let admitted = (|| {
            let direct = service["manifest"]["actions"][action]["mode"] == "command";
            let params = body.get("params").cloned().unwrap_or_else(|| json!({}));
            let p = if direct {
                lasso_workflows::automation::direct_plan(&service, action, &params)?
            } else {
                if params != json!({}) {
                    return Err(denied("invalid_workflow"));
                }
                lasso_workflows::plan_action(&service, action, &params)?
            };
            tree(rt, &service, &p, direct)?;
            let (schedule, mut due, policy) = declared_schedule(&service, action, &declaration)?;
            let family = if service["source"] == "manual" {
                key.into()
            } else {
                format!(
                    "{:x}",
                    Sha256::digest(
                        serde_json::to_vec(&(
                            "coop-family",
                            &owner,
                            &id,
                            action,
                            &body["scheduleId"]
                        ))
                        .unwrap()
                    )
                )
            };
            if let Some(old) = self.engine.runs().iter().find(|r| r.key == family) {
                due = old.due_at_ms;
            }
            let epoch = if let Some(epoch) = self.engine.cooperative_epoch() {
                epoch.into()
            } else {
                let mut bytes = [0; 32];
                getrandom::fill(&mut bytes).map_err(|_| denied("entropy_unavailable"))?;
                format!("{:x}", Sha256::digest(bytes))
            };
            let binding = Binding {
                epoch,
                owner,
                stored: if direct {
                    Some(StoredInput {
                        reference: None,
                        binding: rt
                            .command_action_binding(&id, action, input(&service, &params, true))
                            .map_err(|_| denied("unsupported_action"))?,
                    })
                } else {
                    None
                },
            };
            let run = self.engine.submit_cooperative(
                &family,
                &service,
                action,
                due,
                schedule,
                policy.unwrap_or(Policy {
                    concurrency_policy: ConcurrencyPolicy::SkipIfRunning,
                    failure_policy: FailurePolicy::Record,
                }),
                binding.clone(),
            )?;
            rt.anchor_workflows(&binding.epoch)
                .map_err(|_| denied("workflow_storage"))?;
            Ok::<_, PlanError>(run)
        })();
        match admitted {
            Ok(id) => (202, json!({"runId":id})),
            Err(e) => failure(&e.code),
        }
    }
}
struct Commands<'a> {
    rt: &'a mut Runtime,
    binding: &'a str,
}
impl CooperativeExecutor for Commands<'_> {
    fn authorize(&mut self, r: &Run, p: &PlannedAction) -> lasso_workflows::Result<()> {
        if r.binding()
            .and_then(|b| b.stored.as_ref())
            .is_some_and(|v| v.reference.is_some())
            || r.service["ownerBinding"] != self.binding
            || self
                .rt
                .inventory
                .services
                .get(r.service["manifest"]["id"].as_str().unwrap_or(""))
                != Some(&r.service["manifest"])
        {
            return Err(denied("authority_changed"));
        }
        let direct = r.binding().is_some_and(|b| b.stored.is_some());
        check(self.rt, &r.service, p, direct)?;
        if direct {
            let expected = &r.binding().unwrap().stored.as_ref().unwrap().binding;
            let id = r.service["manifest"]["id"]
                .as_str()
                .ok_or_else(|| denied("authority_changed"))?;
            if self
                .rt
                .command_action_binding(id, &p.action_id, input(&r.service, &p.parameters, true))
                .ok()
                .as_ref()
                != Some(expected)
            {
                return Err(denied("authority_changed"));
            }
        }
        Ok(())
    }
    fn start(&mut self, c: Claim<'_>) -> Observation {
        let t = &c.run.tasks[c.task];
        let s = &c.run.service;
        let mut command = input(s, &t.parameters, c.binding.stored.is_some());
        if let CommandOrigin::DeclaredSchedule {
            workflow, schedule, ..
        } = command.origin
        {
            command.origin = CommandOrigin::DeclaredSchedule {
                workflow,
                schedule,
                due_ms: Some(c.run.due_at_ms),
            };
        }
        if self
            .rt
            .claim_workflow(
                &c.binding.epoch,
                &c.binding.owner,
                &key(c.run, c.task, c.attempt),
                s["manifest"]["id"].as_str().unwrap_or(""),
                &t.action_id,
                command,
            )
            .is_err()
        {
            return Observation::Unknown;
        }
        Observation::Pending
    }
    fn poll(&mut self, c: Claim<'_>, cancel: bool) -> Observation {
        let k = key(c.run, c.task, c.attempt);
        let Some(row) = self.rt.command_run(&c.binding.owner, &k) else {
            return Observation::Unknown;
        };
        match row.outcome {
            Outcome::Claimed => {
                if cancel && self.rt.cancel_command(&c.binding.owner, &k).is_err() {
                    return Observation::Unknown;
                }
                Observation::Pending
            }
            Outcome::Exited if row.exit_code == Some(0) => Observation::Succeeded,
            Outcome::Cancelled => Observation::Cancelled,
            Outcome::Uncertain => Observation::Unknown,
            _ => Observation::Failed { retry_safe: false },
        }
    }
}
pub(super) fn tick(s: &mut Scheduled, rt: &mut Runtime, binding: &str) -> Result<()> {
    s.engine
        .retire_owned(|family, old, next, batch| {
            let mut keys = std::collections::BTreeSet::new();
            for row in batch {
                for (task, t) in row.tasks.iter().enumerate() {
                    for attempt in 1..=t.attempts {
                        if !keys.insert(key(row, task, attempt)) {
                            return Err(denied("duplicate_claim"));
                        }
                    }
                }
            }
            rt.retire_workflow(family, old, next, &keys)
                .map_err(|_| denied("retirement_failed"))
        })
        .map_err(|e| anyhow::anyhow!("{}", e.code))?;
    s.engine
        .tick_cooperative(now(), &mut s.cursor, &mut Commands { rt, binding })
        .map_err(|e| anyhow::anyhow!("{}", e.code))?;
    Ok(())
}
