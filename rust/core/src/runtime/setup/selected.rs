//! One setup chain advanced only by the supervisor.
use super::*;
use lasso_process::task::{Completion, OwnedTask, TaskFailure, TaskState};
use std::collections::VecDeque;
struct Active {
    controller: OwnedTask,
    outputs: Vec<String>,
}
pub(in crate::runtime) struct SelectedSetup {
    id: String,
    step: String,
    binding: String,
    pending: VecDeque<Prepared>,
    active: Option<Active>,
    cancelled: bool,
    uncertain: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupState {
    Pending,
    Succeeded,
    Failed,
    Cancelled,
    Unknown,
}
impl Runtime {
    /// The operator root must already be durable. No child starts here.
    pub fn begin_selected_setup(&mut self, id: &str, step: &str, binding: &str) -> Result<()> {
        self.broker_effect_allowed()?;
        ensure!(self.setup_task.is_none(), "setup already active");
        let (tasks, actual) = self.prepare_setup(id, step)?;
        ensure!(binding == actual, "setup definition changed");
        let cfg = self.config_for_run(id)?;
        let cwd = self.materialize(id, &cfg)?;
        for task in &tasks {
            task.spec.validate()?;
            literal_arguments(&task.spec)?;
            outputs_present(&cwd, &task.outputs)?;
        }
        self.persist("setup_reserved", Some(id))?;
        self.setup_task = Some(SelectedSetup {
            id: id.to_owned(),
            step: step.to_owned(),
            binding: actual,
            pending: tasks.into(),
            active: None,
            cancelled: false,
            uncertain: false,
        });
        Ok(())
    }
    pub fn cancel_selected_setup(&mut self) -> Result<()> {
        let run = self.setup_task.as_mut().context("no setup operation")?;
        run.cancelled = true;
        if let Some(active) = &run.active {
            active.controller.request_cancel();
        }
        Ok(())
    }
    pub fn advance_selected_setup(&mut self) -> SetupState {
        self.advance_with(OwnedTask::start)
    }
    fn advance_with(&mut self, start: Starter) -> SetupState {
        let Some(mut run) = self.setup_task.take() else {
            return SetupState::Unknown;
        };
        // Loss of custody is irreversible for this supervisor, even during drain.
        let state = if run.uncertain {
            SetupState::Unknown
        } else {
            run.advance_inner(self, start).unwrap_or(SetupState::Failed)
        };
        run.uncertain = state == SetupState::Unknown;
        if matches!(state, SetupState::Pending | SetupState::Unknown) {
            self.setup_task = Some(run);
        }
        state
    }
    pub(in crate::runtime) fn drain_setup(&mut self) -> Result<()> {
        if self.setup_task.is_none() {
            return Ok(());
        }
        self.cancel_selected_setup()?;
        let deadline = std::time::Instant::now() + Duration::from_secs(12);
        loop {
            match self.advance_selected_setup() {
                SetupState::Pending => {
                    ensure!(
                        std::time::Instant::now() < deadline,
                        "pending setup cleanup"
                    );
                    std::thread::sleep(Duration::from_millis(10));
                }
                SetupState::Unknown => bail!("uncertain setup cleanup"),
                _ => return Ok(()),
            }
        }
    }
}
type Starter = fn(&Path, LaunchSpec, Duration) -> std::result::Result<OwnedTask, TaskFailure>;
impl SelectedSetup {
    fn advance_inner(&mut self, rt: &mut Runtime, start: Starter) -> Result<SetupState> {
        if let Some(active) = &mut self.active {
            let outcome = match active.controller.poll() {
                Ok(TaskState::Running) => return Ok(SetupState::Pending),
                Ok(TaskState::Terminal(out)) => out,
                Err(_) => return Ok(SetupState::Unknown),
            };
            let completed = self.active.take().context("setup controller lost")?;
            match outcome.completion() {
                Completion::Cancelled => return Ok(SetupState::Cancelled),
                Completion::TimedOut => return Ok(SetupState::Failed),
                Completion::Exited => {
                    ensure!(outcome.exit_code() == Some(0), "setup command failed")
                }
            }
            rt.verify_run(&self.id, &rt.config_for_run(&self.id)?)?;
            ensure!(
                outputs_present(&rt.run_path(&self.id), &completed.outputs)?,
                "missing setup output"
            );
            if !self.pending.is_empty() {
                return Ok(SetupState::Pending);
            }
        }
        if self.pending.is_empty() {
            rt.persist("setup_completed", Some(&self.id))?;
            return Ok(SetupState::Succeeded);
        }
        if self.cancelled {
            return Ok(SetupState::Cancelled);
        }
        let task = self.pending.pop_front().context("missing setup task")?;
        rt.verify_run(&self.id, &rt.config_for_run(&self.id)?)?;
        ensure!(
            rt.setup_binding(&self.id, &self.step)? == self.binding,
            "changed setup inputs"
        );
        if outputs_present(&rt.run_path(&self.id), &task.outputs)? && task.optional {
            return Ok(SetupState::Pending);
        }
        literal_arguments(&task.spec)?;
        rt.broker_effect_allowed()?;
        let controller = match start(&rt.custodian, task.spec, task.timeout) {
            Ok(t) => t,
            Err(TaskFailure::Rejected) => return Ok(SetupState::Failed),
            Err(_) => return Ok(SetupState::Unknown),
        };
        self.active = Some(Active {
            controller,
            outputs: task.outputs,
        });
        Ok(SetupState::Pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uncertain_start_quarantines_last_and_intermediate_steps() {
        for step in ["first", "after"] {
            let d = tempfile::tempdir().unwrap();
            let root = d.path().join("workspace");
            drop(lasso_state::create_private_workspace(&root).unwrap());
            let services = d.path().join("services");
            let folder = services.join("demo");
            std::fs::create_dir_all(&folder).unwrap();
            let exe = std::env::current_exe().unwrap();
            let pin = format!("{:x}", Sha256::digest(std::fs::read(&exe).unwrap()));
            let manifest = serde_json::json!({"id":"demo","name":"demo","executable":exe,"args":["sleep"],"setup":{"nativeSubcommandsSha256":pin,"steps":{
                "first":{"executable":exe,"args":["task-first"]},
                "after":{"executable":exe,"args":["task-next"],"depend_on":["first"]}
            }}});
            std::fs::write(folder.join("service.json"), manifest.to_string()).unwrap();
            let mut rt = Runtime::open(&root, &services, &exe).unwrap();
            let binding = rt.setup_binding("demo", step).unwrap();
            rt.begin_selected_setup("demo", step, &binding).unwrap();
            assert_eq!(
                rt.advance_with(|_, _, _| Err(TaskFailure::WorkerUnavailable)),
                SetupState::Unknown
            );
            assert_eq!(
                rt.advance_with(|_, _, _| panic!("advanced after loss of custody")),
                SetupState::Unknown
            );
            rt.cancel_selected_setup().unwrap();
            assert_eq!(rt.advance_selected_setup(), SetupState::Unknown);
            assert!(rt.drain_setup().is_err());
            assert!(rt.begin_selected_setup("demo", step, &binding).is_err());
            assert!(rt.shutdown().is_err());
        }
    }
}
