# SPEC-2609 · Native Darwin managed terminal custody

Status: Active / Development. Issue #2609 under #2551 and #2379; consumer TUI #375.
Base: develop171d28a3. No release, publication, deployment or existing-state writes.

## D1 · Independent Darwin PTY
Implement rust/process/src/pty_darwin.rs as a dormant child of the existing Unix
custody module. Preserve the original unreaped child/process-group authority and
Tree::stop; never adopt PID files or invent a second group owner. Allocate real
openpty ends, close-on-exec descriptors, private bounded capture, controlling
terminal/session, checked1..1000 geometry and bounded non-retried input. Retain
real partial/uncertain write outcomes without replay. Health/ports remain refused.
Join and drain the capture owner, including spawn failure and native EOF/error;
ordinary status does not expose private terminal bytes.

## D2 · Suspend-aware lease clock
Use Darwin CLOCK_MONOTONIC_RAW (mach_continuous_time equivalent) for elapsed
leases, not wall-clock or mach_absolute_time. Apple documents this clock as
including system sleep. Prove monotonic progress and process SIGSTOP/CONT passage
on an actual Mac. Keep documented system-sleep semantics distinct from an actual
machine-suspend experiment; shared hosted runners must not be put to sleep.
Source: https://developer.apple.com/documentation/kernel/1646199-mach_continuous_time

## D3 · Original custody and native proof
Generated Darwin tests must observe actual I/O, resize, EOF and original child
plus descendant drain after normal stop, owner loss and failed spawn. Retain
native identity before namespace/process exit, do not signal numerical process
groups after reaping the original leader, and preserve uncertain cleanup as a
failed result. Cross compilation is source evidence only. Test both native
Apple Silicon and Intel when required by current catalog/support policy.

## D4 · Admission and integration gates
Keep production process/Core/API policy unchanged until distinct source review
and actual Mac backend proof pass. Coordinate shared lib.rs/custody.rs/custodian,
fixture and HTTP gates with the root before editing. Integrate only after #2551
with exact typed client and actual Rust TUI keyboard80x24/120x36 proof, viewer and
controller denial/expiry, detach/reattach, terminal restoration and owner loss.
No source-only, Linux or backend-only evidence grants HTTP/UI/host qualification.

## Delivery
Signed immediate pushes, distinct exact-head review, PR into develop, required
checks, normal eligible merge under root integration custody, exact postmerge
proof and issue/worktree closure. Preserve failure roots and other owners' state.

### D3 qualification refinements
Always attempt readable final bytes before interpreting POLLERR/HUP; POLLNVAL
is an immediate capture failure. Add an actual immediate-close tail fixture,
late controlled reader-descriptor failure (move ownership, close once, no stale
File/double-close), and a raw slave that stops reading to force actual native
backpressure/partial write and verify once-only input quarantine. Test failure
injection is compiled only in the dormant qualification binary. These controls
must run natively before any admission; they cannot replace owner EOF/loss or
integrated HTTP/TUI gates.

### D3 owner-pipe qualification
Run the dormant PTY under a separate generated helper using the unchanged Tree.
Hold kernel exit observations for that original helper, its session leader and
leaf, after checking image/birth/ancestry. Closing the actual parent control pipe
must stop/drain both members before a clean helper exit. A controlled helper
unwind must also drain the group while returning failure, distinct from ordinary
success. This is owner EOF/unwind proof, not an assertion that an uncatchable
custodian kill can be cleaned by destructor code or proof of HTTP integration.
D3 review correction: a failed stdin read is never EOF. The controlled unwind
requires its exact control byte and a fixed generated marker written by an
unwinding guard after Tree cleanup; unrelated nonzero exits cannot satisfy it.
Original helper/session/leaf kernel exit checks remain mandatory independently.
D3 completion correction: successful test-child exit alone is insufficient.
Failed-exec qualification requires an exclusive fixed completion marker written
only after all32 observed refusals and descriptor assertions. Leaf readiness is
published by the actual leaf function and awaited before loss/EOF controls, so
an empty --exact selection or skipped role cannot masquerade as a live leaf.
Clock children already require an actual observed SIGSTOP; other children require
their native output/owner-ready/witness behavior, independently of exit status.

## D7 · Darwin dead-session group refusal

Actual native trials reached I/O/resize/final EOF but existing group cleanup
returned EPERM for an already-dead original leader. Keep normal Unix and Windows
behavior unchanged. Only the dormant checked-setsid backend may retain a Darwin
original identity. An EPERM exception requires that same unreaped child, stable
owner/parent/group/birth, positive zombie state and complete bounded kernel group
lists containing only that original zombie, rechecked before wait. Any additional
member, missing metadata, live or foreign identity refuses. No numeric adoption,
new session authority, broader descendant or atomic namespace claim. Real Darwin
live-leader, live-descendant and mismatched original controls precede activation.

### Darwin stream EOF is separate from group drain
XNU revokes the controlling terminal at session-leader exit. The generated leaf
ignores HUP before readiness and must remain alive after actual joined stream EOF.
Original dead-leader clearance must still refuse while that leaf exists; only
the retained Tree's group stop plus the held original leaf exit observation
qualifies descendant drain. Do not invent a capture error for genuine EOF or
use EOF alone to claim process ownership released. Production authority and
non-Darwin behavior remain unchanged.
