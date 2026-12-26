# SPEC-2409 · Fresh protected Broker provisioning

Active under #2379 and #2300, SPEC-2202 R1/R5/R7.

## B1 · Exclusive creation

The supervisor may create new identity material only for an explicit, leased,
pristine #2300 generated root with no existing Broker directory. Require the
real owner, bound physical root and original producer snapshots. Reject an
existing directory, link, partial identity, concurrent creator or existing
store without writing to it. Neither a read nor a failed readiness probe
authorizes provisioning. Generate three distinct OS-random 32-byte secrets,
private to the supervisor and its intended Broker. Persist only the reference
owner-only envelope on Unix or current-user DPAPI on Windows, using fixed
workspace-derived paths and the verified OS transport binding. No unprotected
fallback. Never log the envelope, process environment or child output.

## B2 · Lifecycle and admission

Use verified catalog artifacts and the existing custodian for bounded
initialization, key availability, owned startup and stop. Validate the exact
private probe before enrollment. Preserve failed or interrupted state and
block implicit retries, adoption or destructive reset. Keep unsupported hosts
unavailable. Require approved local request provenance and current setup
authority before HTTP mutation. Coordinate operator onboarding with #2410
before reporting complete setup. No ambient credentials or live adoption.

## B3 · Proof

Exercise isolated generated roots with the actual pinned Broker and previous
reader. Include duplicate, redirected, drifted, interrupted and unavailable
cases, restart, cleanup, HTTP origin and authorization and absence of private
output. Distinguish staged producer evidence from installed browser,
cross-platform, rollback and overall qualification.

## B4 · Restart and socket custody

For the generated Linux profile, require the kernel peer PID on the actual
Broker connection to match the supervised live launch before issuing any
authenticated request. Bind the private socket to its observed device and
inode and remove only that matching socket after confirmed stop. Never
unlink an unknown endpoint. An enrolled restart must verify the unchanged
protected envelope, owner and current lease before consuming the fixed
identity. Do not expose a generic secret reader, import new identity or
initialize a second key. Prove the previous reader, actual process restart,
same identity, refusal before request on peer mismatch and cleanup.
