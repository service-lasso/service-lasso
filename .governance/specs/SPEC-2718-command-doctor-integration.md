# SPEC-2718 — Command and Doctor custody integration

Development under #2718, #2340 and #2416; integrate the signed scoped #2418
command owner with current develop without adopting unrelated private history.
SPEC-2340 OWN-1, TERM-1, REC-1, SEQ-1 and PROOF-1 and SPEC-2416 DR1–DR5 remain
binding. Existing lifecycle, scheduling and authorization contracts remain in force.

## Integration acceptance

- I1: Both command and Doctor custody remain owned by the supervisor across
  disconnects. Admission serializes incompatible mutations and asynchronous
  owners without losing actor, declaration or policy checks. Reads and safe
  progress remain responsive; capacity exhaustion fails before effects.
- I2: Cancellation, authority loss, shutdown and owner interruption never report
  terminal success before confirmed descendant cleanup. Durable admission and
  scoped replay prevent duplicate effects; unresolved custody remains fenced.
- I3: Private request payloads, commands, environment and process output never
  cross policy worker frames or public projections. Unsupported workflow, action
  form and reload paths remain unqualified.
- I4: Repeat the original #2340 terminal HTTP and #2416 Doctor proofs with real
  generated-process contention, disconnect, cancellation and crash/reopen, no
  runtime PATH, plus unchanged lifecycle and scheduling gates on Linux and Windows.
  Record exact candidate and repeat scoped proof after protected develop merge.
  Source tests, hosted platform and installed qualification remain distinct.

- I5: For the observed unrelated Windows lifecycle start failure, retain a
  bounded test-only closed diagnostic at the existing assertion. Preserve its
  original expected status, timing and custody, and expose no raw response.
  Run the focused case and original hosted suite; preserve both prior failures.

- I6: Distinguish private Broker credential writing from generated directory
  and store-file owner normalization with closed stage labels and allowlisted
  error codes. Preserve permissions, deadlines, inputs, teardown and redaction.
  Verify actual generated fixture and controlled known/unknown failure paths;
  retain the prior ambiguous Windows failure without inferring its cause.
