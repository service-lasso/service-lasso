//! Guarded hook phase preflight. No lifecycle dispatch until durable claims exist.
use super::doctor::Prepared;
use super::*;
use sha2::{Digest, Sha256};

impl Runtime {
    /// Bind a declared phase, never an operator-supplied command.
    pub fn hook_binding(&self, id: &str, phase: &str) -> Result<String> {
        Ok(self.prepare_hooks(id, phase)?.binding)
    }
    fn prepare_hooks(&self, id: &str, phase: &str) -> Result<Prepared> {
        ensure!(
            matches!(
                phase,
                "preRestart"
                    | "postRestart"
                    | "preUpgrade"
                    | "postUpgrade"
                    | "rollback"
                    | "onFailure"
            ),
            "unknown hook phase"
        );
        self.validate_task_owner(id)?;
        let manifest = &self.inventory.services.get(id).context("unknown service")?;
        let steps = manifest
            .get("hooks")
            .and_then(|v| v.get(phase))
            .and_then(V::as_array)
            .context("undeclared phase")?;
        ensure!(!steps.is_empty() && steps.len() <= 32, "hook count");
        for step in steps {
            ensure!(step.get("cwd").is_none_or(V::is_string), "invalid hook cwd");
            for field in ["args", "env"] {
                ensure!(
                    !serde_json::to_string(&step[field])?.contains('$'),
                    "hook interpolation not supported"
                );
            }
        }
        let mut plan = self.prepare_steps(id, &json!({"enabled":true,"steps":steps}))?;
        let root = self.inventory.root.join(id);
        for step in &mut plan.steps {
            let env = &mut step.spec.env;
            env.insert("SERVICE_ID".into(), id.into());
            env.insert(
                "SERVICE_ROOT".into(),
                root.to_str().context("service root")?.into(),
            );
            env.insert("SERVICE_HOOK_PHASE".into(), phase.into());
            step.spec.validate()?;
        }
        let hash = Sha256::digest(serde_json::to_vec(&(
            "native-hook-v1",
            phase,
            id,
            root,
            &plan.binding,
        ))?);
        plan.binding = format!("hook-{hash:x}");
        Ok(plan)
    }

    // No public execution path until the lifecycle journal can own hook claims.
    #[cfg(test)]
    fn trial_phase(&mut self, id: &str, phase: &str, binding: &str) -> Result<V> {
        use lasso_process::task::{Completion, OwnedTask, TaskState};
        let mut rows = vec![];
        let mut blocked = false;
        let count = self.prepare_hooks(id, phase)?.steps.len();
        for index in 0..count {
            let mut plan = self.prepare_hooks(id, phase)?;
            ensure!(plan.binding == binding, "hook inputs changed");
            let step = plan.steps.remove(index);
            directory(&directory(&self.base, "run")?, id)?;
            let mut task = OwnedTask::start(&self.custodian, step.spec, step.timeout)?;
            let result = loop {
                match task.poll()? {
                    TaskState::Running => std::thread::sleep(Duration::from_millis(10)),
                    TaskState::Terminal(outcome) => break outcome,
                }
            };
            ensure!(result.completion() != Completion::Cancelled, "cancelled");
            let timeout = result.completion() == Completion::TimedOut;
            let exit = if timeout { None } else { result.exit_code() };
            let ok = !timeout && exit == Some(0);
            rows.push(
                json!({"ok":ok,"exitCode":exit,"timedOut":timeout,"failurePolicy":step.policy}),
            );
            if !ok && step.policy == doctor::DoctorFailurePolicy::Block {
                blocked = true;
                break;
            }
        }
        Ok(json!({"ok":!blocked,"blocked":blocked,"steps":rows}))
    }
}
#[cfg(test)]
mod tests;
