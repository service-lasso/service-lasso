# Same installed Rust TUI recovery proof

SPEC-2194 R3 / #2197. This Linux-only, opt-in acceptance driver uses an explicitly
selected existing installed Rust TUI, the real Rust engine and recovery supervisor.
It never installs a client, opens the live workspace, changes TUI source or sends
refresh/retry keys. It requires Python 3, tmux and Linux `/proc`.

Build engine and supervisor from the candidate tree using their locked Cargo
manifests. Supply absolute executable paths and a **new** output directory:

```sh
python3 rust/recovery/tui-proof.py \
  --supervisor "$PWD/rust/supervisor/target/debug/lasso-supervisor-experiment" \
  --engine "$PWD/rust/engine/target/debug/lasso-engine-prototype" \
  --tui /home/maxbarrass/projects/service-lasso/service-lasso/services/@tui/.state/extracted/current/service-lasso-tui-rs \
  --output /tmp/lasso-tui-recovery-proof-unique
```

The driver creates disposable nonempty snapshots (2 initial rows, 5 candidate
rows), a malformed rollback candidate and synthetic random credentials. Credentials
travel only in environment/private pipes and HTTP headers. The isolated tmux
server inherits the client credential; no token is placed in its command line.
The supervisor's bounded `LASSO_RECOVERY_DELAY_MS=6500` makes loss of current data
observable at the existing client polling cadence.

The same actual executable PID must display initial inventory, explicit Stale/Unavailable outage
after an external engine SIGKILL through a Linux pidfd (after executable and parent checks), fresh recovery, successful activation and failed
candidate rollback to the immediately previous 5-row snapshot. Each recovered
frame must advance `Last success`; independent API reads must advance
`generatedAt` and match distinctive inventory IDs/counts. Cached timestamp and
wrong inventory assertions are exercised as negative controls. HTTP authentication,
read-only mutation denial, stale generation refusal and explicit outage are checked.
An independent thread probes the owned worker listener throughout and requires
unchanged identity with no observed failure; transition events also bind worker
PID/address/identity, stable API origin, new engine PID and generation.

`summary.json` binds input SHA256 hashes, actual client PID, events, timestamps,
probe count and results. Separate terminal captures retain each transition.
Output and stderr are checked for synthetic-token exposure. The private control
pipe requests shutdown, then owned engine/worker exits are verified. `finally`
closes the private pipe on failure and tears down only this driver's tmux server;
all snapshots are temporary. Retain failed output as evidence, using a fresh path
for each retry. The script deliberately refuses to overwrite an evidence directory.

This is direct local Linux PTY/client behavior evidence, not Windows TUI,
installation, package upgrade, production-service, crash-resistant supervisor,
release, or deployment qualification. Worker probe success is sampled service
continuity, while API recovery is allowed to interrupt reads and measured
separately. A malformed trusted-local snapshot proves candidate startup rollback;
it does not claim persistent package rollback.
