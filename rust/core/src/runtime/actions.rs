//! Manifest-selected native command preparation. No process is launched here.
use super::*;
use crate::action_payload;
use std::io::Read;

/// This checks declaration compatibility only. The gateway still has to
/// authenticate the owner and authorize each invocation independently.
pub fn supported_run_permissions(declared: Option<&V>) -> bool {
    declared.is_none_or(|value| {
        value.as_array().is_some_and(|grants| {
            grants.is_empty()
                || matches!(grants.as_slice(), [grant] if grant == "service.action.run")
        })
    })
}

/// Selected by authenticated orchestration, never from caller source metadata.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CommandOrigin {
    Manual,
    Schedule,
}
#[derive(Clone, Copy)]
pub struct CommandInput<'a> {
    pub params: &'a V,
    pub inline: Option<&'a V>,
    pub reference_id: Option<&'a str>,
    pub confirmed: bool,
    pub origin: CommandOrigin,
}
impl Runtime {
    /// Binds a command declaration and its private input to current workspace
    /// custody. The API must independently authenticate/authorize the owner.
    pub fn command_action_binding(
        &self,
        id: &str,
        action_id: &str,
        input: CommandInput<'_>,
    ) -> Result<String> {
        Ok(self.prepare_command(id, action_id, input)?.0)
    }

    // The launch description and inputs never cross the policy worker boundary.
    pub(super) fn prepare_command(
        &self,
        id: &str,
        action_id: &str,
        input: CommandInput<'_>,
    ) -> Result<(String, LaunchSpec, Duration)> {
        let CommandInput {
            params,
            inline,
            reference_id,
            confirmed,
            origin,
        } = input;
        part(id)?;
        part(action_id)?;
        ensure!(!self.blocked, "workspace recovery required");
        self.validate_current()?;
        let m = self.inventory.services.get(id).context("unknown service")?;
        validate_policy(m)?;
        ensure!(
            m.get("execservice").is_none() && m["role"] != "provider",
            "unbound action provider"
        );
        let action = m["actions"][action_id]
            .as_object()
            .context("unknown action")?;
        ensure!(
            action.keys().all(|k| matches!(
                k.as_str(),
                "label"
                    | "description"
                    | "mode"
                    | "command"
                    | "args"
                    | "cwd"
                    | "env"
                    | "timeoutSeconds"
                    | "requiredState"
                    | "requiresConfirmation"
                    | "manualOnly"
                    | "permissions"
                    | "payload"
                    | "schedules"
                    | "nativeSubcommandsSha256"
            )),
            "unsupported action declaration"
        );
        ensure!(
            action.get("mode").is_none_or(|v| v == "command"),
            "unsupported action mode"
        );
        for key in ["requiresConfirmation", "manualOnly"] {
            if let Some(value) = action.get(key) {
                ensure!(value.is_boolean(), "invalid action flag");
            }
        }
        ensure!(
            action.get("manualOnly") != Some(&json!(true)) || origin == CommandOrigin::Manual,
            "manual_only_action"
        );
        ensure!(
            action.get("requiresConfirmation") != Some(&json!(true)) || confirmed,
            "confirmation required"
        );
        ensure!(
            supported_run_permissions(action.get("permissions")),
            "unsupported action permissions"
        );
        match action
            .get("requiredState")
            .and_then(V::as_str)
            .unwrap_or("any")
        {
            "any" => (),
            "running" => ensure!(self.running(id), "action_state_rejected"),
            "stopped" => ensure!(!self.running(id), "action_state_rejected"),
            _ => bail!("unsupported action state"),
        }
        if let Some(state) = action.get("requiredState") {
            ensure!(state.is_string(), "invalid action state");
        }
        ensure!(
            params.is_object() && serde_json::to_vec(params)?.len() <= 65_536,
            "invalid action params"
        );
        action_payload::authorize(action.get("payload"), inline.is_some(), reference_id)?;
        // A native run directory belongs to the leased workspace. References
        // cannot select paths in the source checkout or another service.
        let reference = if let Some(reference_id) = reference_id {
            part(reference_id)?;
            let cfg = self.config_for_run(id)?;
            self.verify_run(id, &cfg)?;
            let directory = self.run_path(id).join(".state").join("action-payloads");
            plain(&directory, true)?;
            let path = directory.join(format!("{reference_id}.json"));
            plain(&path, false)?;
            let mut bytes = Vec::new();
            fs::File::open(path)?.take(65_537).read_to_end(&mut bytes)?;
            ensure!(bytes.len() <= 65_536, "action_payload_too_large");
            Some(
                lasso_state::decode_bounded_json(&bytes)
                    .map_err(|_| anyhow::anyhow!("invalid_action_payload_ref"))?,
            )
        } else {
            None
        };
        let payload = action_payload::resolve(
            action.get("payload"),
            inline,
            reference_id.zip(reference.as_ref()),
        )?;
        let (program, _) = self.command(id)?;
        setup::native_program(&program)?;
        ensure!(
            action
                .get("command")
                .is_none_or(|v| v == &m["executable"]
                    || v.as_str().is_some_and(|s| Path::new(s) == program)),
            "action requires service executable"
        );
        let file = fs::File::open(&program)?;
        let mut hash = sha2::Sha256::new();
        let expected = file.metadata()?.len();
        ensure!(
            expected <= 512 * 1024 * 1024
                && std::io::copy(&mut file.take(expected + 1), &mut hash)? == expected,
            "action program changed"
        );
        use sha2::Digest;
        ensure!(
            action.get("nativeSubcommandsSha256")
                == Some(&json!(format!("{:x}", hash.clone().finalize()))),
            "native action program not approved"
        );
        let cfg = self.config_for_run(id)?;
        let cwd = self.run_path(id);
        ensure!(
            action.get("cwd").is_none_or(|v| v == "${SERVICE_ROOT}"),
            "unsupported action cwd"
        );
        let args: Vec<String> = action
            .get("args")
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()?
            .unwrap_or_default();
        let mut env = cfg.env.clone();
        if let Some(values) = action.get("env") {
            let values = values.as_object().context("invalid action environment")?;
            ensure!(values.len() <= 64, "oversize action environment");
            for (key, value) in values {
                ensure!(
                    !key.is_empty()
                        && key.len() <= 128
                        && key
                            .bytes()
                            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                        && !key.starts_with("SERVICE_")
                        && !key.starts_with("LD_")
                        && !key.starts_with("DYLD_")
                        && !matches!(key.as_str(), "PATH" | "COMSPEC" | "SYSTEMROOT"),
                    "unsupported action environment key"
                );
                let value = value.as_str().context("invalid action environment value")?;
                ensure!(
                    value.len() <= 4096 && !value.contains("${") && !value.contains('\0'),
                    "unsupported action environment value"
                );
                env.insert(key.clone(), value.into());
            }
        }
        bind_environment(&mut env, action_id, origin, params, &payload)?;
        let seconds = action
            .get("timeoutSeconds")
            .map(|v| v.as_u64().context("invalid action timeout"))
            .transpose()?
            .unwrap_or(300);
        ensure!((1..=300).contains(&seconds), "invalid action timeout");
        let spec = LaunchSpec {
            program,
            args,
            cwd,
            env,
            ports: vec![],
            health: None,
            log_capacity: 65_536,
            startup_timeout_ms: 5000,
            lease_path: Some(self.base.join("run").join(id).join("action-custody.lock")),
        };
        setup::literal_arguments(&spec)?;
        #[cfg(debug_assertions)]
        if let Some(directory) = std::env::var_os("LASSO_TEST_COMMAND_BINDING") {
            use sha2::Digest;
            let fields = [
                ("workspace", serde_json::to_vec(&self.workspace_root)?),
                ("inventory", serde_json::to_vec(&self.inventory.digest)?),
                (
                    "data_path_record",
                    serde_json::to_vec(&self.saved.data_paths.get(id))?,
                ),
                (
                    "run_directory_exists",
                    serde_json::to_vec(&spec.cwd.exists())?,
                ),
                (
                    "service_data_exists",
                    serde_json::to_vec(&spec.cwd.join("data").exists())?,
                ),
                ("action", serde_json::to_vec(&action)?),
                ("params", serde_json::to_vec(&params)?),
                (
                    "payload",
                    serde_json::to_vec(&(&payload.value, &payload.metadata, reference_id))?,
                ),
                ("program", serde_json::to_vec(&spec.program)?),
                ("args", serde_json::to_vec(&spec.args)?),
                ("cwd", serde_json::to_vec(&spec.cwd)?),
                ("env", serde_json::to_vec(&spec.env)?),
                ("lease", serde_json::to_vec(&spec.lease_path)?),
            ];
            let fields: BTreeMap<_, _> = fields
                .into_iter()
                .map(|(name, bytes)| {
                    (
                        name.to_owned(),
                        format!("{:x}", sha2::Sha256::digest(bytes)),
                    )
                })
                .collect();
            let path = PathBuf::from(directory).join(format!("{id}-{action_id}.json"));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    let _ = std::io::Write::write_all(&mut file, &serde_json::to_vec(&fields)?);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    if let Ok(previous) = fs::read(&path).and_then(|bytes| {
                        serde_json::from_slice::<BTreeMap<String, String>>(&bytes)
                            .map_err(std::io::Error::other)
                    }) {
                        for (name, value) in &fields {
                            if previous.get(name) != Some(value) {
                                eprintln!("generated command changed component: {name}");
                            }
                        }
                    }
                }
                Err(_) => (),
            }
        }
        hash.update(serde_json::to_vec(&(
            &self.workspace_root,
            &self.inventory.digest,
            id,
            action_id,
            action,
            params,
            &payload.value,
            &payload.metadata,
            reference_id,
            confirmed,
            origin == CommandOrigin::Manual,
            &spec,
            seconds,
        ))?);
        Ok((
            format!("{:x}", hash.finalize()),
            spec,
            Duration::from_secs(seconds),
        ))
    }
}

fn bind_environment(
    env: &mut BTreeMap<String, String>,
    action: &str,
    origin: CommandOrigin,
    params: &V,
    payload: &action_payload::Payload,
) -> Result<()> {
    // Windows environment keys are case insensitive. Never leave a shadow
    // variable which could change the meaning of a supervisor-owned field.
    env.retain(|k, _| !k.to_ascii_uppercase().starts_with("SERVICE_LASSO_ACTION_"));
    for (key, value) in [
        ("SERVICE_LASSO_ACTION_ID", action),
        ("SERVICE_LASSO_TARGET_ACTION_ID", action),
        (
            "SERVICE_LASSO_RUN_SOURCE",
            match origin {
                CommandOrigin::Manual => "manual",
                CommandOrigin::Schedule => "scheduler",
            },
        ),
        ("SERVICE_LASSO_WORKFLOW_ID", ""),
        ("SERVICE_LASSO_SCHEDULE_ID", ""),
        ("SERVICE_LASSO_STEP_ID", ""),
        ("SERVICE_LASSO_PARENT_ACTION_ID", ""),
        (
            "SERVICE_LASSO_ACTION_PAYLOAD_REF",
            payload.metadata["referenceId"].as_str().unwrap_or_default(),
        ),
        (
            "SERVICE_LASSO_ACTION_PAYLOAD_SOURCE",
            payload.metadata["source"]
                .as_str()
                .context("missing payload source")?,
        ),
    ] {
        env.retain(|k, _| !k.eq_ignore_ascii_case(key));
        env.insert(key.into(), value.into());
    }
    for (key, value) in [
        ("SERVICE_LASSO_ACTION_PARAMS", params),
        ("SERVICE_LASSO_ACTION_PAYLOAD", &payload.value),
        (
            "SERVICE_LASSO_ACTION_INLINE_METADATA",
            &payload.metadata["inline"],
        ),
    ] {
        env.insert(key.into(), serde_json::to_string(value)?);
    }
    Ok(())
}

#[test]
fn command_environment_separates_inputs_and_overrides_shadow_metadata() -> Result<()> {
    let mut env = BTreeMap::from([
        ("service_lasso_action_params".into(), "shadow".into()),
        ("Service_Lasso_Run_Source".into(), "dagu".into()),
    ]);
    let payload = action_payload::resolve(
        Some(
            &json!({"inline":true,"references":true,"allowMixed":true,"recordInlineFields":["label"]}),
        ),
        Some(&json!({"value":2,"label":"visible","private":"test"})),
        Some(("source", &json!({"value":1,"other":true}))),
    )?;
    bind_environment(
        &mut env,
        "capture",
        CommandOrigin::Schedule,
        &json!({"value":3}),
        &payload,
    )?;
    assert_eq!(env["SERVICE_LASSO_RUN_SOURCE"], "scheduler");
    assert_eq!(env["SERVICE_LASSO_ACTION_PARAMS"], r#"{"value":3}"#);
    assert_eq!(
        serde_json::from_str::<V>(&env["SERVICE_LASSO_ACTION_PAYLOAD"])?,
        json!({"value":2,"label":"visible","private":"test","other":true})
    );
    assert_eq!(
        env["SERVICE_LASSO_ACTION_INLINE_METADATA"],
        r#"{"label":"visible"}"#
    );
    assert_eq!(env["SERVICE_LASSO_ACTION_PAYLOAD_REF"], "source");
    assert_eq!(env["SERVICE_LASSO_ACTION_PAYLOAD_SOURCE"], "mixed");
    assert_eq!(env["SERVICE_LASSO_TARGET_ACTION_ID"], "capture");
    assert_eq!(env.len(), 12);
    Ok(())
}
