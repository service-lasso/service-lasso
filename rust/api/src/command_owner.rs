//! Pending replies are observers. Dropping one cannot surrender process custody.
use super::{Call, Query, Role, Runtime};
use anyhow::{Context, Result, ensure};
use lasso_api::{
    action_requests::{Request, Source},
    action_responses::{self, CommandStatus, Completed},
};
use lasso_native::runtime::{
    CommandInput, CommandOrigin,
    commands::{Outcome, Run},
};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;
type Reply = (u16, V);
type Sender = oneshot::Sender<Reply>;
struct Waiter {
    owner: String,
    key: String,
    request: Request,
    reply: Sender,
}
#[derive(Default)]
pub(super) struct Pending {
    waiters: Vec<Waiter>,
    custody: Vec<(String, String, [u8; 32])>,
}
fn error(code: u16, label: &str) -> Reply {
    (code, json!({"ok":false,"error":label,"code":label}))
}
fn timestamp(value: Option<u64>) -> Result<String> {
    let n = i64::try_from(value.context("missing timestamp")?)?;
    Ok(chrono::DateTime::from_timestamp_millis(n)
        .context("timestamp")?
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}
fn completed(row: &Run, w: &Waiter) -> Result<Reply> {
    let status = match row.outcome {
        Outcome::Exited if row.exit_code == Some(0) => CommandStatus::Succeeded,
        Outcome::Exited | Outcome::Cancelled => CommandStatus::Failed,
        Outcome::TimedOut => CommandStatus::Timeout,
        _ => return Ok(error(503, "command_outcome_uncertain")),
    };
    let done = Completed {
        run_id: w.key.clone(),
        service_id: row.service.clone(),
        action_id: row.action.clone(),
        status,
        started_at: timestamp(row.started)?,
        finished_at: timestamp(row.finished)?,
        duration_ms: row.elapsed.context("missing duration")?,
        exit_code: row.exit_code,
        signal: None,
    };
    let mut result = action_responses::command(&done, &w.request, None, Source::Manual)?;
    result["run"]["nativeCompletion"] = json!(row.outcome);
    Ok((200, result))
}
fn target<'a>(rt: &Runtime, q: &'a Query) -> Option<(String, &'a str)> {
    let p: Vec<_> = q.target.split('/').collect();
    if q.method != "POST" || p.len() != 7 || !lasso_api::scheduled::route(q) {
        return None;
    }
    let id = p[3].replace("%40", "@");
    let manifest = rt.inventory.services.get(&id)?;
    let action = manifest["actions"].get(p[5])?.as_object()?;
    (action.get("mode").is_none_or(|v| v == "command")).then_some((id, p[5]))
}
pub(super) fn handles(rt: &Runtime, q: &Query) -> bool {
    q.target.starts_with("/api/native/command-runs/") || target(rt, q).is_some()
}
impl Pending {
    pub(super) fn tick(
        &mut self,
        rt: &mut Runtime,
        admitted: bool,
        auth: &super::doctor_operations::Authorization,
    ) -> Result<()> {
        for (owner, key, actor) in &self.custody {
            if !admitted || !auth.allows(actor) {
                let _ = rt.cancel_command(owner, key);
            }
        }
        rt.poll_commands()?;
        self.custody.retain(|(owner, key, _)| {
            rt.command_run(owner, key)
                .is_some_and(|r| r.outcome == Outcome::Claimed)
        });
        let mut i = 0;
        while i < self.waiters.len() {
            let w = &self.waiters[i];
            if w.reply.is_closed() {
                self.waiters.swap_remove(i);
                continue;
            }
            let row = rt
                .command_run(&w.owner, &w.key)
                .context("missing command")?;
            if row.outcome == Outcome::Claimed {
                i += 1;
                continue;
            }
            let reply =
                completed(row, w).unwrap_or_else(|_| error(503, "command_outcome_uncertain"));
            let _ = self.waiters.swap_remove(i).reply.send(reply);
        }
        Ok(())
    }
    pub(super) fn accept(&mut self, rt: &mut Runtime, q: &Query, call: Call) {
        if q.role != Role::Admin {
            let _ = call.reply.send(error(403, "permission_denied"));
            return;
        }
        let owner = format!(
            "{:x}",
            Sha256::digest([q.binding.as_bytes(), &call.actor].concat())
        );
        if let Some(path) = q.target.strip_prefix("/api/native/command-runs/") {
            let reply = inspect(rt, &owner, path, &call);
            let _ = call.reply.send(reply);
            return;
        }
        if self.waiters.len() >= 16 {
            let _ = call.reply.send(error(503, "command_capacity"));
            return;
        }
        let mut admit = || -> Result<(Request, String)> {
            let (id, action) = target(rt, q).context("missing command")?;
            let request = Request::parse(&serde_json::to_vec(&call.body)?)?;
            ensure!(
                request.source == Source::Manual
                    && request.confirmed
                    && request.workflow_id.is_none()
                    && request.schedule_id.is_none()
                    && request.step_id.is_none()
                    && request.parent_action_id.is_none(),
                "untrusted command context"
            );
            let key = call.key.as_ref().context("missing key")?;
            let params = V::Object(request.params.clone());
            let inline = request.payload.clone().map(V::Object);
            rt.claim_command(
                &owner,
                key,
                &id,
                action,
                CommandInput {
                    params: &params,
                    inline: inline.as_ref(),
                    reference_id: request.payload_ref.as_deref(),
                    confirmed: true,
                    origin: CommandOrigin::Manual,
                },
            )?;
            Ok((request, key.clone()))
        };
        match admit() {
            Ok((request, key)) => {
                if rt
                    .command_run(&owner, &key)
                    .is_some_and(|r| r.outcome == Outcome::Claimed)
                    && !self
                        .custody
                        .iter()
                        .any(|(o, k, _)| o == &owner && k == &key)
                {
                    self.custody.push((owner.clone(), key.clone(), call.actor));
                }
                self.waiters.push(Waiter {
                    owner,
                    key,
                    request,
                    reply: call.reply,
                });
            }
            Err(_error) => {
                #[cfg(debug_assertions)]
                if std::env::var_os("LASSO_TEST_COMMAND_DIAGNOSTIC").is_some() {
                    let chain = format!("{_error:#}");
                    let category = [
                        ("command replay conflict", "replay_binding"),
                        ("workspace recovery required", "workspace_recovery"),
                        ("manifest drift requires review", "manifest_drift"),
                        ("native action program not approved", "program_pin"),
                        ("action program changed", "program_changed"),
                        (
                            "setup argument requires file or interpreter binding",
                            "unsupported_argument",
                        ),
                        ("missing Windows SystemRoot", "system_root"),
                        ("invalid_action_payload_ref", "payload_reference"),
                        ("command_preparation", "other_preparation"),
                    ]
                    .into_iter()
                    .find_map(|(needle, label)| chain.contains(needle).then_some(label))
                    .unwrap_or("other");
                    eprintln!("generated command diagnostic: {category}");
                }
                let _ = call.reply.send(error(409, "command_rejected"));
            }
        }
    }
}
fn inspect(rt: &Runtime, owner: &str, path: &str, call: &Call) -> Reply {
    let (key, cancel) = match (call.method.as_str(), path.strip_suffix("/cancel")) {
        ("GET", None) => (path, false),
        ("POST", Some(key)) if call.body == json!({"confirm":true}) => (key, true),
        _ => return error(409, "invalid_command_request"),
    };
    // A disconnected client only has its original idempotency key.
    let key = if key == "by-key" {
        let Some(key) = call.key.as_deref() else {
            return error(409, "missing_command_key");
        };
        key
    } else {
        key
    };
    let Some(row) = rt.command_run(owner, key) else {
        return error(404, "unknown_command");
    };
    if cancel && rt.cancel_command(owner, key).is_err() {
        return error(409, "command_not_active");
    }
    (
        if cancel { 202 } else { 200 },
        json!({"contractVersion":"native-command-v1","runId":key,
        "serviceId":row.service,"actionId":row.action,"state":row.outcome,"cancelRequested":cancel}),
    )
}
