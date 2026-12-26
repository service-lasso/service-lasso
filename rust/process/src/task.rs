//! Owned one-shot controller. Raw bytes stay private and are never formatted.
use crate::{output::LineCounts, LaunchSpec, OwnedService, Request, Snapshot};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    Exited,
    TimedOut,
    Cancelled,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskFailure {
    Rejected,
    LaunchAmbiguous,
    ProtocolAmbiguous,
    CleanupAmbiguous,
    WorkerUnavailable,
}
impl std::fmt::Display for TaskFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Rejected => "task declaration rejected",
            Self::LaunchAmbiguous => "task launch or cleanup unconfirmed",
            Self::ProtocolAmbiguous => "task status or cleanup unconfirmed",
            Self::CleanupAmbiguous => "task cleanup unconfirmed",
            Self::WorkerUnavailable => "task controller unavailable",
        })
    }
}
impl std::error::Error for TaskFailure {}
/// Controller observations, independent of actor polling. Wall time can be absent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskTiming {
    pub began_at_ms: Option<u64>,
    pub finished_at_ms: Option<u64>,
    pub elapsed_ms: u64,
}
fn wall_ms() -> Option<u64> {
    let value = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis();
    u64::try_from(value)
        .ok()
        .filter(|v| *v <= 9_007_199_254_740_991)
}
/// Confirmed terminal metadata plus private bounded output. No Debug/Serialize.
pub struct TerminalOutcome {
    completion: Completion,
    snapshot: Option<Box<Snapshot>>,
    timing: TaskTiming,
}
impl TerminalOutcome {
    pub fn timing(&self) -> TaskTiming {
        self.timing
    }
    pub fn completion(&self) -> Completion {
        self.completion
    }
    pub fn exit_code(&self) -> Option<i32> {
        self.snapshot.as_ref().and_then(|s| s.exit_code)
    }
    pub fn pid(&self) -> Option<u32> {
        self.snapshot.as_ref().map(|s| s.pid)
    }
    pub fn stdout(&self) -> &[u8] {
        self.snapshot.as_ref().map_or(&[], |s| s.stdout.as_slice())
    }
    pub fn stderr(&self) -> &[u8] {
        self.snapshot.as_ref().map_or(&[], |s| s.stderr.as_slice())
    }
    pub fn stdout_dropped(&self) -> u64 {
        self.snapshot.as_ref().map_or(0, |s| s.stdout_dropped)
    }
    pub fn stderr_dropped(&self) -> u64 {
        self.snapshot.as_ref().map_or(0, |s| s.stderr_dropped)
    }
    pub fn counts(&self) -> Option<&LineCounts> {
        self.snapshot.as_ref()?.output.as_ref()?.counts.as_ref()
    }
    pub fn output_complete(&self) -> bool {
        self.stdout_dropped() == 0
            && self.stderr_dropped() == 0
            && self.counts().is_some_and(|c| {
                c.stdout.eof && c.stderr.eof && c.stdout.complete && c.stderr.complete
            })
    }
}
pub enum TaskState {
    Running,
    Terminal(TerminalOutcome),
}
/// The supervisor retains this owner across HTTP request disconnects.
pub struct OwnedTask {
    cancel: Arc<AtomicBool>,
    result: Receiver<Result<TerminalOutcome, TaskFailure>>,
    consumed: bool,
}
impl OwnedTask {
    pub fn start(
        custodian: &Path,
        spec: LaunchSpec,
        timeout: Duration,
    ) -> Result<Self, TaskFailure> {
        if !custodian.is_absolute()
            || timeout.is_zero()
            || timeout > Duration::from_secs(300)
            || spec.health.is_some()
            || !spec.ports.is_empty()
            || spec.validate().is_err()
        {
            return Err(TaskFailure::Rejected);
        }
        let custodian = custodian.to_owned();
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or(TaskFailure::Rejected)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let (tx, result) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("owned-task-controller".into())
            .spawn(move || {
                let began = Instant::now();
                let began_at_ms = wall_ms();
                let outcome = execute(&custodian, spec, deadline, &worker_cancel);
                let finished_at_ms = wall_ms();
                let outcome = outcome.and_then(|mut value| {
                    let elapsed_ms = u64::try_from(began.elapsed().as_millis())
                        .ok()
                        .filter(|v| *v <= 9_007_199_254_740_991)
                        .ok_or(TaskFailure::WorkerUnavailable)?;
                    value.timing = TaskTiming {
                        began_at_ms,
                        finished_at_ms,
                        elapsed_ms,
                    };
                    Ok(value)
                });
                let _ = tx.send(outcome);
            })
            .map_err(|_| TaskFailure::WorkerUnavailable)?;
        Ok(Self {
            cancel,
            result,
            consumed: false,
        })
    }
    /// Nonblocking and idempotent. Completion is released only through poll.
    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
    pub fn poll(&mut self) -> Result<TaskState, TaskFailure> {
        if self.consumed {
            return Err(TaskFailure::WorkerUnavailable);
        }
        match self.result.try_recv() {
            Ok(result) => {
                self.consumed = true;
                result.map(TaskState::Terminal)
            }
            Err(TryRecvError::Empty) => Ok(TaskState::Running),
            Err(TryRecvError::Disconnected) => {
                self.consumed = true;
                Err(TaskFailure::WorkerUnavailable)
            }
        }
    }
}
impl Drop for OwnedTask {
    fn drop(&mut self) {
        self.request_cancel();
    }
}
fn execute(
    custodian: &Path,
    spec: LaunchSpec,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<TerminalOutcome, TaskFailure> {
    // A pre-launch cancellation causes no process effects.
    if cancel.load(Ordering::Acquire) {
        return Ok(TerminalOutcome {
            completion: Completion::Cancelled,
            snapshot: None,
            timing: TaskTiming::default(),
        });
    }
    if Instant::now() >= deadline {
        return Ok(TerminalOutcome {
            completion: Completion::TimedOut,
            snapshot: None,
            timing: TaskTiming::default(),
        });
    }
    let mut owner = OwnedService::launch(custodian, &spec, deadline)
        .map_err(|_| TaskFailure::LaunchAmbiguous)?;
    loop {
        let completion = if cancel.load(Ordering::Acquire) {
            Some(Completion::Cancelled)
        } else if Instant::now() >= deadline {
            Some(Completion::TimedOut)
        } else {
            None
        };
        if let Some(completion) = completion {
            let snapshot = owner
                .stop_snapshot()
                .map_err(|_| TaskFailure::CleanupAmbiguous)?;
            return confirmed(snapshot, owner.launch_pid, None, completion);
        }
        // The control reply has its own bounded budget. Expiring the task
        // deadline while reading a valid status must not poison teardown IPC.
        let state = owner
            .request_before(Request::Status, Instant::now() + Duration::from_millis(250))
            .map_err(|_| TaskFailure::ProtocolAmbiguous)?;
        if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
            continue;
        }
        if state.pid != owner.launch_pid || (state.running && state.exit_code.is_some()) {
            return Err(TaskFailure::ProtocolAmbiguous);
        }
        if !state.running {
            let snapshot = owner
                .finish_task()
                .map_err(|_| TaskFailure::CleanupAmbiguous)?;
            return confirmed(
                snapshot,
                owner.launch_pid,
                state.exit_code,
                Completion::Exited,
            );
        }
        thread::sleep(
            Duration::from_millis(10).min(deadline.saturating_duration_since(Instant::now())),
        );
    }
}

fn confirmed(
    snapshot: Snapshot,
    pid: u32,
    code: Option<i32>,
    completion: Completion,
) -> Result<TerminalOutcome, TaskFailure> {
    if pid == 0 || snapshot.running || snapshot.pid != pid || snapshot.exit_code != code {
        return Err(TaskFailure::ProtocolAmbiguous);
    }
    Ok(TerminalOutcome {
        completion,
        snapshot: Some(Box::new(snapshot)),
        timing: TaskTiming::default(),
    })
}
