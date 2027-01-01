//! The supervisor alone issues confirmations and consumes protected inputs.
use super::*;
use anyhow::Context;
use lasso_api::Role;

fn public_id(raw: &str) -> String {
    format!(
        "{}-{}-{}-{}-{}",
        &raw[..8],
        &raw[8..12],
        &raw[12..16],
        &raw[16..20],
        &raw[20..]
    )
}
fn digest(items: &V) -> String {
    format!("{:x}", Sha256::digest(items.to_string()))
}
fn reject_tool(code: &str) -> V {
    json!({"isError":true,"content":[{"type":"text","text":json!({"contractVersion":"service-lasso-mcp.v1","error":{"code":code,"message":"Operation unavailable"},"safety":{"mutating":false,"redacted":true}}).to_string()}]})
}
fn success(data: V) -> V {
    json!({"content":[{"type":"text","text":data.to_string()}],"structuredContent":data})
}
fn key_allowed(s: &str) -> bool {
    use std::sync::LazyLock;
    static PRIVATE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)gh[pousr]_|xox[a-z]-|(?:AKIA|ASIA)[A-Z0-9]{16}|[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}|^(?:sk-|password:|passwd:|secret:|token:|cookie:|credential:|private[_-]?key:)").unwrap()
    });
    (8..=200).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._:-".contains(&c))
        && !PRIVATE.is_match(s)
}
fn public_operation(r: &Record) -> V {
    let v = &r.operation;
    let id = v["operationId"]
        .as_str()
        .unwrap()
        .strip_prefix("mcp-operation-")
        .unwrap();
    let (status, summary) = match v["status"].as_str() {
        Some("queued") => ("queued", "Awaiting dispatch."),
        Some("cancelled") => ("cancelled", "Cancelled before dispatch."),
        Some("succeeded") => ("succeeded", "Operation completed."),
        Some("unknown_after_crash") => ("failed", "Outcome unknown after supervisor exit."),
        _ => ("failed", "Operation failed."),
    };
    let queued = status == "queued";
    json!({"operationId":format!("mcp-operation-{}",public_id(id)),"action":v["actionId"],"status":status,
        "phase":v["phase"],"progress":if queued{0}else{100},"summary":summary,
        "createdAt":v["createdAt"],"startedAt":(!matches!(status,"queued"|"cancelled")).then_some(&v["createdAt"]),"updatedAt":v["updatedAt"],"completedAt":(!queued).then_some(&v["updatedAt"]),"expiresAt":v["expiresAt"],
        "targetIds":r.confirmed_targets,"correlationId":format!("mcp-operation-correlation-{}",public_id(v["correlationId"].as_str().unwrap())),
        "cancellationSupported":queued,"outcome":(!queued).then_some(status),"ownership":"own"})
}
impl Operations {
    /// Only an existing MCP setup owner may inspect or replay an unknown setup.
    /// Replay still goes through the ordinary confirmation and fingerprint checks.
    pub fn setup_recovery_control(&self, q: &Query, original: &V) -> bool {
        if q.role != Role::Configuration
            || q.method != "POST"
            || q.target != "/api/mcp"
            || self.setup_run.is_some()
            || original["jsonrpc"] != "2.0"
            || original["method"] != "tools/call"
            || !(original["id"].is_i64()
                || original["id"].as_str().is_some_and(|id| id.len() <= 128))
            || !original["params"].is_object()
        {
            return false;
        }
        let unknown = |r: &Record| {
            r.queue.is_none()
                && r.binding == q.binding
                && r.operation["actionId"] == "setup_step_run"
                && r.operation["status"] == "unknown_after_crash"
        };
        if !self.records.values().any(unknown) {
            return false;
        }
        match original["params"]["name"].as_str() {
            Some("service_lasso_list_operations" | "service_lasso_operation_status") => true,
            Some("service_lasso_run_setup_step") => {
                let args = &original["params"]["arguments"];
                let Some(key) = args["idempotencyKey"].as_str().filter(|s| key_allowed(s)) else {
                    return false;
                };
                if !args.is_object() || args["execute"] != true {
                    return false;
                }
                let receipt = digest(&json!(["operator", q.binding, digest(&json!(key))]));
                self.records.get(&receipt).is_some_and(unknown)
            }
            _ => false,
        }
    }

    fn inspect_guarded(&self, q: &Query, tool: &str, args: &V) -> V {
        let now = stamp(0);
        let mut rows: Vec<_> = self
            .records
            .values()
            .filter(|r| {
                r.queue.is_none()
                    && r.binding == q.binding
                    && r.operation["expiresAt"]
                        .as_str()
                        .is_some_and(|s| s > now.as_str())
            })
            .map(public_operation)
            .collect();
        let mut data = json!({"contractVersion":"service-lasso-mcp-operation.v1","generatedAt":now,
            "safety":{"mutating":false,"redacted":true,"omittedSensitiveFields":["raw commands and subprocess output","logs and unbounded errors","credentials, tokens, cookies, and secret values","configuration bodies and environment values","absolute workspace, service, artifact, and log paths","confirmation phrases and idempotency keys"]}});
        let Some(obj) = args.as_object() else {
            return reject_tool("invalid_request");
        };
        if tool == "service_lasso_list_operations" {
            if obj
                .keys()
                .any(|k| !matches!(k.as_str(), "cursor" | "limit" | "includeAllActors"))
                || obj.get("includeAllActors").is_some_and(|v| v != false)
            {
                return reject_tool("invalid_request");
            }
            let limit = match obj.get("limit") {
                None => 50,
                Some(n) => match n.as_u64().filter(|n| (1..=100).contains(n)) {
                    Some(n) => n as usize,
                    None => return reject_tool("invalid_request"),
                },
            };
            let cursor = match obj.get("cursor") {
                None => 0,
                Some(v) => match v.as_str().and_then(|s| {
                    s.parse::<usize>()
                        .ok()
                        .filter(|n| n.to_string() == s && *n <= rows.len())
                }) {
                    Some(n) => n,
                    None => return reject_tool("invalid_cursor"),
                },
            };
            rows.sort_by(|a, b| {
                b["createdAt"]
                    .as_str()
                    .cmp(&a["createdAt"].as_str())
                    .then(a["operationId"].as_str().cmp(&b["operationId"].as_str()))
            });
            let end = (cursor + limit).min(rows.len());
            data["pagination"] = json!({"limit":limit,"total":rows.len(),"nextCursor":(end<rows.len()).then(||end.to_string())});
            data["operations"] = json!(&rows[cursor..end]);
        } else {
            if obj.len() != 1 {
                return reject_tool("invalid_request");
            }
            let Some(row) = rows
                .into_iter()
                .find(|v| v["operationId"] == args["operationId"])
            else {
                return reject_tool("operation_not_found");
            };
            data["operation"] = row;
            if tool == "service_lasso_cancel_operation" {
                data["cancellation"] = json!({"result":"too_late","terminal":true});
            }
        }
        success(data)
    }
    pub fn guarded(&mut self, rt: &mut Runtime, q: &Query, original: &V) -> Result<Reply> {
        let tool = original["params"]["name"].as_str().unwrap_or_default();
        let args = original["params"]
            .get("arguments")
            .cloned()
            .unwrap_or(json!({}));
        let result = if !lasso_api::guarded_tool(q.role, tool) {
            reject_tool("unsupported_tool")
        } else if matches!(
            tool,
            "service_lasso_operation_status"
                | "service_lasso_list_operations"
                | "service_lasso_cancel_operation"
        ) {
            let mut response = self.inspect_guarded(q, tool, &args);
            if tool == "service_lasso_cancel_operation"
                && q.role == Role::Updates
                && response["structuredContent"]["operation"]["status"] == "queued"
            {
                let reservation = self.reserved.as_ref().context("missing reservation")?;
                let record = &mut self
                    .records
                    .get_mut(&reservation.key)
                    .context("missing queued record")?;
                ensure!(
                    record.binding == q.binding
                        && public_operation(record)["operationId"] == args["operationId"],
                    "invalid queue binding"
                );
                finish(&mut record.operation, "cancelled");
                self.save(rt)?;
                self.reserved = None;
                let mut data = self.inspect_guarded(q, tool, &args)["structuredContent"].take();
                data["safety"]["mutating"] = json!(true);
                data["cancellation"] = json!({"result":"requested","terminal":true});
                response = success(data);
            }
            response
        } else {
            self.protected_action(rt, q, tool, &args)?
        };
        Ok((
            200,
            json!({"jsonrpc":"2.0","id":original["id"],"result":result}),
        ))
    }
    fn protected_action(&mut self, rt: &mut Runtime, q: &Query, tool: &str, args: &V) -> Result<V> {
        let action = match (q.role, tool) {
            (Role::Updates, "service_lasso_check_updates") => "update_check",
            (Role::Updates, "service_lasso_download_update") => "update_download",
            (Role::Updates, "service_lasso_install_update") => "update_install",
            (Role::RuntimeAdmin, "service_lasso_start_all") => "runtime_start_all",
            (Role::RuntimeAdmin, "service_lasso_stop_all") => "runtime_stop_all",
            (Role::Lifecycle, "service_lasso_reload_runtime") => "runtime_reload",
            (Role::Configuration, "service_lasso_set_autostart") => "runtime_set_autostart",
            (Role::Lifecycle, "service_lasso_start_service") => "service_start",
            (Role::Lifecycle, "service_lasso_stop_service") => "service_stop",
            (Role::Lifecycle, "service_lasso_restart_service") => "service_restart",
            (Role::Configuration, "service_lasso_run_setup_step") => "setup_step_run",
            (Role::Configuration, "service_lasso_install_service") => "service_install",
            (Role::Configuration, "service_lasso_configure_service") => "service_configure",
            _ => return Ok(reject_tool("unsupported_tool")),
        };
        let Some(o) = args.as_object() else {
            return Ok(reject_tool("invalid_request"));
        };
        let step = if action == "setup_step_run" {
            let Some(name) = args["stepId"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 128)
            else {
                return Ok(reject_tool("invalid_request"));
            };
            Some(name)
        } else {
            None
        };
        let checking = action == "update_check";
        if checking && (o.contains_key("confirmationId") || o.contains_key("confirmationPhrase")) {
            return Ok(reject_tool("invalid_request"));
        }
        let runtime = action.starts_with("runtime_");
        let startup = action == "runtime_set_autostart";
        let id = if runtime {
            if o.contains_key("serviceId") {
                return Ok(reject_tool("invalid_request"));
            }
            if startup {
                match args["autostart"].as_bool() {
                    Some(true) => "startup-on",
                    Some(false) => "startup-off",
                    None => return Ok(reject_tool("invalid_request")),
                }
            } else {
                "runtime"
            }
        } else {
            let Some(id) = args["serviceId"]
                .as_str()
                .filter(|id| rt.inventory.services.contains_key(*id))
            else {
                return Ok(reject_tool("unknown_service"));
            };
            id
        };
        if o.keys().any(|k| {
            !(step.is_some() && k == "stepId")
                && !(action == "update_install" && k == "force")
                && !(startup && k == "autostart")
                && !matches!(
                    k.as_str(),
                    "execute"
                        | "confirmationId"
                        | "confirmationPhrase"
                        | "confirmationTtlSeconds"
                        | "idempotencyKey"
                        | "serviceId"
                )
        }) || o.get("force").is_some_and(|v| !v.is_boolean())
            || o.get("execute").is_some_and(|v| !v.is_boolean())
            || o.get("idempotencyKey")
                .is_some_and(|v| !v.as_str().is_some_and(key_allowed))
        {
            return Ok(reject_tool("invalid_request"));
        }
        let ttl = match o.get("confirmationTtlSeconds") {
            None => 300,
            Some(n) => match n.as_u64().filter(|n| (1..=900).contains(n)) {
                Some(n) => n,
                None => return Ok(reject_tool("invalid_request")),
            },
        };
        let mut local = q.clone();
        let mut data = json!({"contractVersion":"service-lasso-mcp-guarded-action.v1","generatedAt":stamp(0),"action":action,"correlationId":q.request_id,
            "status":"preflight","ok":true,"idempotency":{"keyId":null,"replayed":false},"summary":"Review and confirm the requested action.","result":null,
            "safety":{"mutating":false,"redacted":true,"omittedSensitiveFields":["secret values and credentials","configuration bodies and environment values","filesystem paths and raw command output","tokens, cookies, private keys, and protocol bodies"]}});
        let profile = if q.role == Role::RuntimeAdmin {
            "administrator"
        } else if q.role == Role::Lifecycle {
            "operator"
        } else {
            "maintainer"
        };
        let force = action == "update_install" && args["force"] == true;
        if force {
            data["summary"] = json!("Review and confirm policy override for the stopped service.");
        }
        let plan_id;
        let targets;
        if args["execute"] != true {
            if o.contains_key("confirmationId") || o.contains_key("confirmationPhrase") {
                return Ok(reject_tool("invalid_request"));
            }
            local.body = json!({"actionId":action,"expectedRevision":q.digest,"definitionRevision":q.digest});
            if action == "update_install" {
                local.body["input"] = json!({"force":force});
            }
            let (status, body) = self.handle(rt, &local, id, "preview")?;
            if status != 200 {
                return Ok(reject_tool(
                    body["code"].as_str().unwrap_or("preflight_failed"),
                ));
            }
            let v = &body["data"];
            plan_id = v["planId"].as_str().unwrap().to_owned();
            let plan = self.plans.get_mut(&plan_id).unwrap();
            let expires = stamp(ttl as i64);
            let confirmation = format!("mcp-confirmation-{}", public_id(&plan_id));
            plan.deadline = Instant::now() + Duration::from_secs(ttl);
            plan.preview["expiresAt"] = json!(expires);
            plan.preview["confirmation"]["id"] = json!(confirmation);
            if action == "update_install" {
                plan.preview["confirmation"]["phraseKey"] =
                    json!(digest(&json!([force, v["confirmation"]["phraseKey"]])));
            }
            if let Some(name) = step {
                let Ok(binding) = rt.setup_binding(id, name) else {
                    self.plans.remove(&plan_id);
                    return Ok(reject_tool("preflight_failed"));
                };
                plan.setup = Some((name.to_owned(), binding));
                plan.preview["confirmation"]["phraseKey"] =
                    json!(digest(&json!([name, v["confirmation"]["phraseKey"]])));
            }
            targets = v["targets"].clone();
            if targets.as_array().unwrap().len() > 100 {
                self.plans.remove(&plan_id);
                return Ok(reject_tool("target_limit"));
            }
            data["confirmation"] = json!({"required":true,"id":confirmation,"status":"pending","expiresAt":expires,"confirmationPhrase":v["confirmation"]["phraseKey"]});
        } else {
            let mut inputs = args.clone();
            if checking {
                let Some(key) = args["idempotencyKey"].as_str() else {
                    return Ok(reject_tool("invalid_request"));
                };
                // No user confirmation for metadata checks. Create a request-local
                // reservation for the common operation ledger, including retries.
                let handle = digest(&json!([q.binding, id, action, key]))[..32].to_string();
                let confirmation = format!("mcp-confirmation-{}", public_id(&handle));
                let receipt = digest(&json!(["operator", q.binding, digest(&json!(key))]));
                if !self.records.contains_key(&receipt) {
                    local.body = json!({"actionId":action,"expectedRevision":q.digest,"definitionRevision":q.digest});
                    let (status, body) = self.handle(rt, &local, id, "preview")?;
                    if status != 200 {
                        return Ok(reject_tool("preflight_failed"));
                    }
                    let mut entry = self
                        .plans
                        .remove(body["data"]["planId"].as_str().unwrap())
                        .unwrap();
                    entry.preview["planId"] = json!(handle);
                    entry.preview["confirmation"]["id"] = json!(confirmation);
                    entry.preview["confirmation"]["phraseKey"] = json!("metadata-check");
                    self.plans.insert(handle, entry);
                }
                inputs["confirmationId"] = json!(confirmation);
                inputs["confirmationPhrase"] = json!("metadata-check");
            }
            let args = &inputs;
            let (Some(confirmation), Some(phrase), Some(key)) = (
                args["confirmationId"].as_str(),
                args["confirmationPhrase"].as_str(),
                args["idempotencyKey"].as_str(),
            ) else {
                return Ok(reject_tool("confirmation_required"));
            };
            plan_id = confirmation
                .strip_prefix("mcp-confirmation-")
                .unwrap_or_default()
                .replace('-', "");
            if !hex(&plan_id, 32)
                || confirmation != format!("mcp-confirmation-{}", public_id(&plan_id))
            {
                return Ok(reject_tool("confirmation_required"));
            }
            let scoped = digest(&json!(key));
            let receipt = digest(&json!(["operator", q.binding, scoped]));
            let replay = self.records.get(&receipt);
            if replay.is_some_and(|r| r.operation["actionId"] != action)
                || self
                    .plans
                    .get(&plan_id)
                    .is_some_and(|p| p.preview["actionId"] != action)
            {
                return Ok(reject_tool("confirmation_mismatch"));
            }
            let replayed = replay.is_some();
            local.body = json!({"idempotencyKey":scoped,"confirmationId":confirmation,"confirmationResponse":phrase,"expectedRevision":q.digest,"planId":plan_id});
            if action == "update_install" {
                local.body["confirmationResponse"] = json!(digest(&json!([force, phrase])));
            }
            if let Some(name) = step {
                local.body["confirmationResponse"] = json!(digest(&json!([name, phrase])));
            }
            let (status, body) = self.handle(rt, &local, id, "execute")?;
            if status != 200 {
                return Ok(reject_tool(
                    body["code"].as_str().unwrap_or("execution_failed"),
                ));
            }
            let record = &self.records[&receipt];
            if cancellable(&record.operation) {
                if !replayed {
                    let mut query = q.clone();
                    query.revision = rt.revision();
                    self.reserved = Some(Reservation {
                        key: receipt,
                        query,
                        dispatch_at: Instant::now() + Duration::from_millis(750),
                    });
                }
                data["safety"]["mutating"] = json!(!replayed);
                return Ok(success(
                    json!({"contractVersion":"service-lasso-mcp-operation-accepted.v1",
                    "generatedAt":stamp(0),"accepted":true,"operation":public_operation(record),"safety":data["safety"]}),
                ));
            }
            let ok = record.operation["status"] == "succeeded";
            targets = json!(record.confirmed_targets);
            data["ok"] = json!(ok);
            data["status"] = json!(if replayed {
                "replayed"
            } else if ok {
                "succeeded"
            } else {
                "failed"
            });
            data["safety"]["mutating"] = json!(!replayed);
            data["correlationId"] = record.operation["correlationId"].clone();
            data["summary"] = json!(if ok {
                "Confirmed operation completed."
            } else {
                "Confirmed operation did not complete successfully."
            });
            data["confirmation"] =
                json!({"required":true,"id":confirmation,"status":"consumed","expiresAt":null});
            data["idempotency"] = json!({"keyId":receipt,"replayed":replayed});
            if ok && (step.is_some() || runtime || release_action(action).is_some()) {
                if !startup && record.flags.is_empty() && !replayed {
                    data["status"] = json!("skipped");
                    data["safety"]["mutating"] = json!(false);
                }
                data["result"] =
                    json!({"targets":targets,"effects":[action],"resultingState":record.flags});
            } else if ok {
                let Some(state) = rt.recorded_flags(&receipt, id, verb(action).unwrap()) else {
                    return Ok(reject_tool("result_unavailable"));
                };
                data["result"] =
                    json!({"targets":targets,"effects":[action],"resultingState":[state]});
            }
        }
        if checking {
            self.plans.remove(&plan_id);
            data["confirmation"] =
                json!({"required":false,"id":null,"status":"not_required","expiresAt":null});
        }
        data["preflight"] = json!({"planId":format!("mcp-plan-{plan_id}"),"targets":targets,"effects":[action],"executable":true,"skippedReason":null,"requiredProfile":profile});
        Ok(success(data))
    }
}

#[cfg(test)]
mod setup_recovery_tests {
    use super::*;

    fn query(role: Role, binding: &str) -> Query {
        Query {
            epoch: 1,
            revision: 1,
            request_id: "test".into(),
            role,
            method: "POST".into(),
            target: "/api/mcp".into(),
            body: json!({}),
            services: vec![],
            audit: vec![],
            digest: "revision".into(),
            binding: binding.into(),
        }
    }
    fn rpc(name: &str, args: V) -> V {
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}})
    }
    #[test]
    fn recovery_fence_accepts_only_original_unknown_setup_and_narrow_rpc() {
        let mut ops = Operations::decode(None).unwrap();
        let q = query(Role::Configuration, "original");
        let key = "setup-replay-key";
        let receipt = digest(&json!(["operator", q.binding, digest(&json!(key))]));
        ops.records.insert(receipt, Record { queue: None, flags: vec![], binding: q.binding.clone(),
            fingerprint: "fixture".into(), confirmed_targets: vec!["setup".into()],
            operation: json!({"actionId":"setup_step_run","serviceId":"setup","status":"unknown_after_crash"}) });
        let list = rpc("service_lasso_list_operations", json!({}));
        let status = rpc("service_lasso_operation_status", json!({"operationId":"x"}));
        let replay = rpc(
            "service_lasso_run_setup_step",
            json!({"execute":true,"serviceId":"setup","stepId":"slow","confirmationId":"x","confirmationPhrase":"x","idempotencyKey":key}),
        );
        assert!(ops.setup_recovery_control(&q, &list));
        assert!(ops.setup_recovery_control(&q, &status));
        assert!(ops.setup_recovery_control(&q, &replay));
        for body in [
            rpc("service_lasso_cancel_operation", json!({})),
            rpc(
                "service_lasso_run_setup_step",
                json!({"execute":true,"idempotencyKey":"different-key"}),
            ),
            rpc("service_lasso_run_setup_step", json!({"execute":false})),
            json!({"jsonrpc":"1.0","id":1,"method":"tools/call","params":{"name":"service_lasso_list_operations"}}),
            json!({"jsonrpc":"2.0","method":"tools/call","params":{"name":"service_lasso_list_operations"}}),
            json!({"jsonrpc":"2.0","id":null,"method":"tools/call","params":{"name":"service_lasso_list_operations"}}),
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"name":"service_lasso_list_operations"}}),
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":[]}),
        ] {
            assert!(!ops.setup_recovery_control(&q, &body));
        }
        assert!(!ops.setup_recovery_control(&query(Role::Lifecycle, "original"), &list));
        assert!(!ops.setup_recovery_control(&query(Role::Configuration, "different"), &list));
        let mut other_route = q.clone();
        other_route.target = "/api/other".into();
        assert!(!ops.setup_recovery_control(&other_route, &list));
        ops.setup_run = Some("live".into());
        assert!(!ops.setup_recovery_control(&q, &list));
        ops.setup_run = None;
        let record = ops.records.values_mut().next().unwrap();
        record.operation["status"] = json!("succeeded");
        assert!(!ops.setup_recovery_control(&q, &list));
        let record = ops.records.values_mut().next().unwrap();
        record.operation["status"] = json!("unknown_after_crash");
        record.operation["actionId"] = json!("declared_action_run");
        assert!(!ops.setup_recovery_control(&q, &list));
    }
}
