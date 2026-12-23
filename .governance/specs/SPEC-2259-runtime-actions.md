# Native runtime orchestration (#2259)

Active. Extends SPEC-2202 R5 and #2249. The supervisor is the sole authority
for ordered start-all, stop-all, reload and the workspace startup preference.
No host login items or services may be modified. Only explicit opt-in applies
on a fresh supervisor launch. Never add automatic starts during recovery of
existing desired or suspended state. Select only enabled autostart manifests
and required dependencies. Do not automatically install missing binaries.

Plan in dependency order and stop in reverse order, preserving already running
services on partial failure. Reload only the current running set, retaining
dependency ownership and refusing stale catalogs or missing dependencies
before stopping anything. Reject unresolved custody and pending retries.
Revalidate exact targets and revision at execution. No silent operation replay
after interruption. Persist the startup setting under the workspace lease.
Do not infer approval for new definitions from an earlier confirmation.

After #2258 lands, connect separate administrator, lifecycle and configuration
identities through the guarded operation ledger. Require matching actor,
action, parameters, revision, epoch, targets and expiry. Prove descriptor and
result compatibility, wrong-role and stale denials, replay, interruption,
real process identity, dependency order, clean shutdown and opt-in startup
using generated catalogs and real SDK clients. No production input or rollout.

Provider integration after #2265. A daemonless provider is never an
orchestration process target or startup root. Verify its configured executable
and declared inputs before accepting dependent group work. A consumer reload
must succeed without starting a provider daemon, and changed provider inputs
must prevent reload before any owned child is stopped.
