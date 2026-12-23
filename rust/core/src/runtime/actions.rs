//! Manifest-selected native command preparation. No process is launched here.
use super::*;
use crate::action_payload;
use std::io::Read;

/// Selected by authenticated orchestration, never from caller source metadata.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CommandOrigin {
    Manual,
    Schedule,
}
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
        if let Some(permissions) = action.get("permissions") {
            ensure!(
                permissions.as_array().is_some_and(Vec::is_empty),
                "unsupported action permissions"
            );
        }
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
        let mut file = fs::File::open(&program)?;
        ensure!(
            file.metadata()?.len() <= 512 * 1024 * 1024,
            "oversize action executable"
        );
        let mut hash = sha2::Sha256::new();
        std::io::copy(&mut file, &mut hash)?;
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
        env.insert(
            "SERVICE_LASSO_ACTION_PARAMS".into(),
            serde_json::to_string(params)?,
        );
        env.insert(
            "SERVICE_LASSO_ACTION_PAYLOAD".into(),
            serde_json::to_string(&payload.value)?,
        );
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
        Ok(format!("{:x}", hash.finalize()))
    }
}
