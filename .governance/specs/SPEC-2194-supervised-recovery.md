# SPEC-2194 · Supervised Rust Core recovery

Active · Development · 23 December 2026 · #2194 · extends SPEC-2185

## R0 · Contract and authority (#2194)

Use only explicitly selected trusted local test executables, disposable snapshot
files, synthetic credentials and an owned fixture service. The supervisor stays
alive throughout. The stable client endpoint must be owned continuously by the
supervisor on numeric IPv4 loopback, even while no engine is ready. Do not
forward client credentials to arbitrary URLs or expose child credentials,
environment values or commands in evidence. Retain read-only API semantics.
No live workspace, real service management, installation, release, automatic
downloads, persistent upgrade journal or production switch. The authority of
the local test driver is its private parent pipe. Do not adopt PIDs.

## R1 · Real engine process (#2195)

Add an explicit supervised mode to the existing engine with arguments
`supervised SNAPSHOT GENERATION`. Use a positive u64 generation and an
environment token LASSO_PROTOTYPE_TOKEN. Bind only 127.0.0.1 on an ephemeral
port. Emit one JSON readiness line with api (origin), mode (supervised),
generation and pid. Require the existing admin token header for GET
`/__lasso/health`, returning generation, pid and ready=true. No health identity
on the ordinary server. Preserve plan and serve and all operator/v2 behavior.
Exit on control stdin EOF even during an incomplete request. Prove the real
process boundary, failure on malformed input, authentication and cleanup.

## R2 · Supervisor and rollback (#2196)

Add opt-in `recover ENGINE SNAPSHOT` to the existing experiment. Read the
client token from LASSO_PROTOTYPE_TOKEN. Run the real engine with a separate
private credential. Validate claimed loopback origin, owned PID, generation
and authenticated health before routing. Give each launch a fresh generation.
Serve only bounded authenticated reads on the stable endpoint. Return an
explicit unavailable result during recovery. Never expose control over HTTP.

Use JSON lines on private pipes. Ready and transition results include event,
api, generation, enginePid, workerPid, workerAddress and workerIdentity where
applicable. Commands carry action and expected generation. Support crash,
activate (engine and snapshot paths) and shutdown. Reject stale instructions
before effects. Document the complete protocol in the supervisor guide.

Detect actual unplanned child death without a restart command. Bound restart
frequency, attempts, launch waits, probes and shutdown. Exhaustion must stop
further automatic starts and leave safe explicit teardown available. Keep
the owned service and its listener responsive through recovery. On deliberate
activation, retain the last healthy selection separately from the candidate.
Fail a real candidate startup, restore the immediately previous selection
under a fresh generation, and verify its distinct data. Never promote an
unhealthy candidate. If restoration fails, fail closed. Use retained child
handles, clean up on EOF and normal shutdown and test unrelated process safety.
Test on native Windows and Linux. Distinguish rollback of a trusted local
binary/snapshot pair from package installation or persistent update recovery.

## R3 · Same-client proof (#2197)

Use an actual existing Rust TUI attached to the stable endpoint in an isolated
Linux terminal. Verify one PID throughout, visible loss of current data and
fresh current data after recovery without retry keys, reconnection commands or
relaunch. Use distinct nonempty snapshot identities/counts for successful
activation and failed-candidate rollback. Prove freshness independently of
cached text, check the same worker identity and listener, and verify API
generation changes. Include bounded negative controls, sanitized evidence
and teardown of all owned resources. Document any client limits explicitly.

## R4 · Integration decision (#2194)

Replay on the exact integrated tree. Require an independent listener observer,
an external kill of the owned engine, evidence of bounded automatic recovery,
successful activation, failed candidate and verified rollback, denied stale
control and actual TUI continuity. Record timings, checks, hosts, gaps and
artifact disposition. Keep the compatibility suite green. API interruption
is allowed and must be measured separately from service continuity.
