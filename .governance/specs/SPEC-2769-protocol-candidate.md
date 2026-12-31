# #2769 proposed command-bound continuation protocol · review required

This document is a proposed architecture, not approval or an implemented profile.
It is bounded to SPEC-2769 RL1–RL4 and has no enrolled signed-update authority.
No product change may proceed until a different reviewer and the coordinator
accept the complete state, channel and native lifetime design below, including
whether the proposed explicit user control is appropriate.

## Entry and authority

Propose a new explicit `serve` option resolved within `runtime_launch.rs` rather
than a new top-level dispatcher; reconcile the exact spelling with #2770 before
implementation. Its retained launcher remains the foreground owner. It alone
creates a dedicated private process-containment owner and the gateway, and owns an
anonymous, narrowly inherited duplex control channel. The channel is a capability:
only explicitly whitelisted endpoint handles are inherited, the child proves its
expected parent/channel and component image before command-custody admission,
and EOF or parent loss revokes the channel. A PID or a caller-supplied channel
name is never sufficient. The launcher reads an explicit, bounded user request to
resume from its already-held input channel after a loss; EOF or anything other
than the exact request refuses. It performs at most one continuation per request,
never polls or starts unattended recovery. The proposed input interface is an
open review decision; noninteractive callers and terminal behavior need a safe,
explicit contract before implementation.

The control channel carries freshly generated owner material and a typed versioned
message; material is not placed in environment variables, command-line arguments,
logs or receipts. Use a new command-bound profile and domain, never broaden the
existing `LASSO_SUPERVISED_HTTP` v1 mode. Before opening runtime, require the
normal held command-custody admission plus the verified channel, exact generation
and owner commitment. Bind the prior locator and its workspace/catalog physical
identities to that admitted command claim; retain the existing native worker guard
and lease as independent fences. Existing v1 and ordinary launcher behavior must
remain unchanged. Details of key derivation and frame layout are deliberately
unselected until the channel and authority model have an independent review.

## Containment and state transitions

`NEW -> LIVE(g) -> LOST(g) -> VERIFIED_EXIT(g) -> ADMITTED(g+1) -> LIVE(g+1)`
is the only successful recovery path. There is no transition from `NEW` or an
unverified/lost channel to `ADMITTED`. The original root's held process object,
verified image and the retained containment object remain live in the owner until
exit is positively observed. On Windows propose suspended gateway creation and
assignment to an unnamed held Job before execution; wait for the original process
handle and Job accounting to report all descendants exited. On Linux propose an
isolated product child acting as dedicated subreaper, with no unrelated children,
original-child identity and completion only after all adopted children are
reaped and `ECHILD` is observed. This proposal must establish that every service
and custodian descendant is actually contained despite nested process behavior;
if native containment, service-tree exit or handle identity cannot be established,
refuse without execution. A signal, sleep, PID lookup, service count, guard lock
or unrelated process exit alone is not this proof.

Before successor creation, revalidate the exact command record, locator,
workspace/catalog and held component identities, prior generation, private
channel and settled journal, then acquire the actual exclusive lease and matching
guard. The successor rechecks these under its own opened handles, atomically
publishes a pending generation, receives worker guard acknowledgement, and only
then arms it for effects. A committed generation consumes the predecessor once;
failed or indeterminate rotation preserves its markers and data and refuses
recovery. No cleanup is authorized by a merely missing locator or observed exit.
Existing owner-custody cleanup and v1 guards cannot be bypassed to make the new
profile work; any required handoff API must be designed and independently
reviewed before use.

## Source and proof boundaries

Prospective owned sources are new launcher containment/channel modules,
`rust/launcher/src/runtime_launch.rs`, a separately versioned gateway profile in
`rust/api/src/bin/lasso-gateway.rs`, and narrowly scoped state/custody primitives
under `rust/state/src/` only where current APIs cannot express the binding.
Coordinate top-level `rust/launcher/src/main.rs` with #2770; this proposal does
not own that file. Existing historical tests remain intact. Before source code,
review the exact existing `CommandCustody` transfer/Drop behavior and reconcile
it with any proposed retained claim; a naive second `create` will refuse the
still-present original lock. Review worker and service process containment as a
whole, including how parent/channel revocation interacts with a live gateway.

Required evidence is real installed launcher and verified images, native Windows
x64/ARM64 and Linux, exact original held owner and full tree exit, single explicit
resume, wrong/foreign/stale and duplicate authority, changed files/markers,
pending/crash-at-every-transition, parent and channel loss, revocation, live
service descendant refusal, unsupported containment, preserved ordinary failure,
retained data, guarded operation exact no-replay, prior-reader behavior, actual
CLI and keyboard TUI reconnect and clean shutdown. Source review, compile checks,
mock peers and test-harness-only custody cannot qualify these claims. The separate
#2771 enrollment/trial protocol is not designed or authorized here.

## Review findings requiring resolution before implementation

The first review found that RL2's lease handoff cannot be implemented by the
parent retaining the exclusive workspace lease while expecting the successor to
acquire it. The design must specify a no-gap admission fence and ordering:
prior gateway and all descendants exit and release their lease/guard; the retained
supervisor holds and verifies an independent exact command-custody fence; only
its authenticated successor can acquire the actual lease/guard and recheck the
prior binding; ordinary and legacy competing entrants must remain excluded for
the entire interval. Current `Runtime::open_profile` requires command custody
when the command lock is present, but that observation alone does not prove all
other readers, old writers and recovery tools honor the proposed fence. Audit and
prove every affected entry before selecting this mechanism. Design the exact
sentinel transition and original/successor `CommandCustody::Drop` responsibilities;
never remove the original record merely to permit a new `create`.

Revocation must be linearized with every effect admission, not merely enqueue a
shutdown signal. A proposed gate atomically closes when the verified private
channel reports EOF or revocation; after that observed transition no new effect
may enter, and already admitted effects must either complete under their valid
lease or leave durable unknown state which refuses replay. Identify every effect
entry and prove the gate cannot be bypassed; if this cannot be done, no positive
continuation is authorized. Observing EOF is distinct from the physical instant
the other process died, and no claim of instantaneous remote detection is made.

Containment is also unselected. Windows must demonstrate that Job assignment,
limits, inherited handles, nested Jobs and breakaway behavior actually retain the
entire supported tree. Linux must demonstrate containment across adopted/orphaned
children and all supported spawn/namespace behavior; a subreaper alone is not a
general confinement guarantee. Unsupported or unverifiable trees refuse rather
than assuming `ECHILD` proves absence outside the containment domain. The exact
stdin/user request frame, behavior on partial input and noninteractive streams,
lease/custody ownership for each crash boundary, and generation commit/revocation
order remain open decisions. A new full independent review must cover their actual
resolved design before product work.
