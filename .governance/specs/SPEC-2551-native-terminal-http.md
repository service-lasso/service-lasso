# SPEC-2551 · Native terminal viewer and controller HTTP

Active Development. Dependency: exact integration a39e181a837a7b8350ed5851c858b4a566061beb.
Issue #2551; consuming TUI #375. No live adoption, publication or promotion.

## T1 · Existing public contract

Implement only the unchanged local operator v2 service terminal routes: metadata,
attach, output?after, input/preview, input/enable, input, resize, input/disable and
detach. Use the existing operator envelope and closed request/response fields.
Compare actual requests/DTOs against src/server/operator-v2-terminal.ts and the
unchanged Go terminal client. Reject duplicate/unknown fields, invalid base64,
invalid dimensions, cursors and methods rather than infer another interface.

## T2 · Authority and custody

Require the existing trusted direct-loopback Host/Origin and authenticated actor;
keep existing role/scope and source guards. Bind viewer and exclusive controller
to actor/client, exact runtime generation, physical workspace/service source and
the native in-process attachment for one launch. Recheck current actor/source
before every effect and before releasing private output. Logout, expiry, source
replacement, restart, stale attachment and owner loss cannot transfer authority.
Use random opaque tokens, held only as hashes; never serialize terminal bodies,
confirmation phrases, credentials or screen bytes into policy-worker requests,
ordinary status, logs, audit, durable records or diagnostics.

## T3 · Transient viewer and control

Viewer lifetime at most 15 minutes; controller at most 5 minutes and preview at
most 60 seconds, all bounded by current session authority. One controller per
native terminal session. Explicit preview and exact confirmation are required;
viewer output does not grant input or resize. Disable/detach release only the
matching reservation and never stop the managed child. Bound all transient maps
to 256 viewers and destroy grants on gateway shutdown. No automatic control replay.

## T4 · Private output

Read the native destructive Screen stream once into a shared bounded transient
history, then serve independent viewer cursors. Preserve real byte order with
canonical base64, <=16 frames/64 KiB per reply, <=4096 encoded characters per part,
256 KiB retained history, monotonic safe-integer sequences and explicit gap/loss
reporting. A cursor ahead of current output is refused. Session identity changes
on every actual launch; no PID-derived or serialized native attachment.

## T5 · Input and resize

Preserve existing interfaces at 4096-byte input bound. Add a separate v2-only
primitive for the existing HTTP contract of 1..48000 decoded bytes, one native
request with a bounded write/backpressure deadline. A partial/interrupted write
never returns full acceptance or triggers resend/replay. Prove full input, real
partial/backpressure, interruption and oversize refusal; retain refusal and
report the gap if a safe extension cannot be proved. Dimensions remain1..1000.

## T6 · Effects and privacy

Audit attach/control/input/resize requests using closed facts and byte counts or
dimensions only, before the effect with fresh authority/source checks afterward.
No raw payload or terminal exception text escapes through an error response.
All operator responses, including denials/parser/body-limit errors, remain no-store.
Disconnect prevents new effects and discards reservations when applicable without
killing a separately owned managed terminal. No implicit launch or configure.

## T7 · Meaningful native proof

Use an unattended real local native gateway and PTY child, plus the pinned catalog
Echo terminal where feasible. Compare output bytes, input, resize, disconnect,
multiple viewers and exclusive control with the unchanged reference. Prove
actor/token/source/generation rotation, expiry, logout, restart, owner loss,
missing declaration, nonterminal service, duplicate credentials, malformed bodies,
cursor gaps, limits and private-output exclusion. Retain failed fixtures/evidence.
Use actual consuming Go/Rust TUI methods before any client-adoption claim.

## T8 · Delivery boundary

Own rust/api terminal modules, narrow facade/gateway wiring, tests/acceptance and
focused native v2 primitive changes explicitly approved by coordinator. Coordinate
shared wiring with root and exact client contracts with tui372. Signed immediate
pushes, distinct exact-head review, actual required/applicable hosted gates,
normal eligible merge and postmerge issue/board/worktree closure remain required.
Unsupported host/declaration/session policies remain explicit refusals and gaps.

## Native input foundation checkpoint

The separate InputV2 request retains the original Input bound. A closed,
synchronized incomplete-input reply keeps the custody channel usable for status,
resize, reads and stop; all other request failures retain existing poisoning.
Real Linux PTYs prove full ordered single-frame delivery, a shorter actual prefix
under backpressure, and peer interruption without complete acceptance. Process
45 tests and strict all-target lint pass. Existing Core terminal3 pass, catalog
Echo remains ignored in this scoped run. HTTP/client qualification is not present.

The native terminal owner now holds opaque directory and declaration descriptors
from launch, checking canonical ancestry, physical identities, single-link source
file, source timestamps and bounded exact declaration semantics. New v2 read,
input and resize methods verify that binding; same-byte directory replacement
cannot inherit a running child. Existing legacy input/read methods retain their
bounds. Actual source replacement denies v2 access while the original child stays
owned and stoppable; source descriptor unit cases also reject edits and symlinks.
This is a native prerequisite only; HTTP/private frame/controller proof remains open.

Native v2 control readiness checks source, current declarations, audit capacity and
occupied effects before the final Broker fence. Checked audit/input/resize calls
accept a late authority callback immediately before their effect. Authorization
refusal never becomes an attempted-input claim. Input failures after transport
admission carry an opaque typed uncertainty marker; the HTTP owner must revoke
control and quarantine uncertain input until a fresh native launch, without
resend or implicit restart. Request audit stores closed byte counts/geometry only,
not a durable terminal command or outcome receipt. Real Core terminal7 cases pass
with the catalog case still ignored in this scoped prerequisite run.

## T9 · Private native timing and geometry

Coordinator approved an optional private Snapshot terminal-status field, populated
only for Screen: actual rows/cols and monotonic session/idle ages. Ordinary status
keeps None omitted and preserves prior bytes. New v2 readers require and validate
this field; missing or contradictory metadata cannot admit a lease or input.
Verify actual older decoding plus legacy reader compatibility and explicit missing
v2-field refusal. No state/journal migration or new rights are introduced.

PTY capture and input/resize maintain monotonic activity. Enforce unchanged
8h session maximum, including pre-existing sessions, rather than starting
authority at API attachment. The actual operator-v2 reference expires authority
only at the session maximum: its15min idle setting purges legacy output in
readTerminalOutput and is not consulted by readOperatorTerminalSnapshot. Keep
private idle age observational; do not invent an idle-based v2 expiry. Custom terminal declaration policies remain
refused by the existing native boundary until separately qualified. Report actual
geometry, never guesses after an unacknowledged resize. Only mechanical fields
are added to owned test constructors; Windows EOF/stop remains with cli110.

T9 foundation proof: all55 Process tests and strict all-target lint pass; seven
Core terminal cases pass (catalog case remains ignored). Real PTY geometry,
activity and session ages are observed. Missing nested fields poison malformed
IPC; absent optional metadata, zero dimensions and contradictory ages refuse v2
frames. Ordinary Snapshot serialization remains byte-identical. Actual previous
5c80a926 library reads a new custodian, and a new reader refuses the actual
previous custodian's missing v2 metadata while explicit legacy calls still work.
Pinned receipts remain in verification/2551/ipc-compatibility.json outside the
source tree. This is private IPC compatibility, not HTTP/client qualification.

## T10 · Private transport preparation

Worker authorization receives only a fixed terminal-owner route template, Null
body and empty service/audit arrays. Actual service, cursor, credential hashes
and parsed private body remain with the native HTTP owner. Static policy rejects
dynamic service labels even when syntactically valid, so URL-carried payloads
cannot enter a policy query. Only canonical32-byte viewer/controller hashes cross
the native actor channel; temporary decoded credential bytes are cleared.

Nine-route header preparation rejects duplicate and route-inappropriate terminal
headers, proxy claims, unknown Service Lasso headers, idempotency and GET bodies.
Host/Origin and actual actor checks remain required at the HTTP boundary. Six
codec/policy/transport tests and strict API library lint pass. This helper alone
does not establish HTTP routing, authorization, issuance or client adoption.

T4 private buffer foundation: native bytes are partitioned into3072-byte frames,
retained within256KiB and erased on eviction/drop. Independent pages share the
same byte sequence; <=16 frames remain below64KiB decoded and96KiB serialized.
A native loss clears earlier continuity and reserves an explicit missing sequence,
so clients receive a gap rather than fabricated content. Future cursors and
sequence exhaustion refuse before mutation. Eight scoped terminal tests and
strict API library lint pass. No native final-output drain or HTTP adoption is
claimed by this in-memory component.

## T11 · Closed native output custody

The current ordinary stop snapshot does not retain the PTY tail. Keep that
interface unchanged. Add an explicit Linux terminal-v2 finish request used only
after a successful v2 metadata admission; it uses the same existing owner stop
authority and waits for bounded PTY capture closure before returning final bytes
and actual geometry/ages. Failure or unconfirmed capture cannot become an empty
success. No Windows EOF/stop implementation changes or new lifecycle rights.

Runtime may retain one bounded transient closed capture per admitted service and
exact launch/source, with v2-only read access. A fresh launch, source drift or
shutdown destroys it; old handles cannot control or read a replacement launch.
Ordinary terminal readers retain their stale-after-stop behavior. Neither closed
bytes nor attachments enter state, audit, ordinary status or recovery journals.
Prove natural exit and explicit stop tail bytes, capture deadline refusal and
old-reader compatibility, including missing v2 producer support before admission.
The HTTP adapter remains gated until this path and actual consumers are proved.

T11 foundation proof: Process57 tests and strict all-target lint pass, including
real natural-exit and explicit-stop final-tail bytes plus false/missing/deadline
reader-closure refusals. New final capture is unavailable until a successful v2
metadata read. Numeric ordinary capture counters retain EOF while PTY bytes and
metadata are removed before accounting. Core9 terminal tests pass (catalog test
remains ignored), including closed read-once capture, no closed control, old
legacy handle refusal, new-launch invalidation, same-bytes source replacement
with no restoration of the destroyed capture, and shutdown destruction. Runtime
retains at most256 closed captures of the existing16KiB native launch bound.
Actual old5c80a926 reader/new custodian and new reader/old producer reproof passes;
the missing-metadata producer cannot admit the new finish request. No HTTP,
consuming-client, catalog or host qualification is inferred from these proofs.

## T12 · Serial private grant owner

Retain at most256 native session owners and256 viewer grants, one controller per
actual session. Each output ring is bounded by256KiB and256 frames, including
tiny native writes; pages keep the existing16-frame limit. Credentials remain
hashes, approvals are one-use and actor-scoped, and global current-actor pruning
releases a logged-out actor's controller. Bind to the existing runtime-owner
generation at gateway integration, not a new fabricated process/PID identity.

A held physical workspace directory poisons this private owner on identity loss.
Source/custody loss keeps an opaque same-launch tombstone; restoring source bytes
cannot create a replacement public session for that same launch. Only an actual
fresh native attachment can replace it. Late source/current/deadline checks
precede grant issuance and output delivery; checked native audit/input/resize
retain their late callbacks. Failed issuance delivery retires the issued grant.
Attempted incomplete input quarantines all new input/control until a fresh launch,
without resend or implicit stop/restart. Session maximum uses actual native age;
viewer/control/preview bounds use both BOOTTIME and UTC. Idle remains observational.

Three unattended direct-owner tests use the actual Runtime/custodian/PTY: peer
viewer isolation, explicit consuming confirmation, exclusivity, logout, real
resize and one input, final drain, failed response delivery, source replacement
and restored-byte refusal, actual new launch, and real48000-byte backpressure
with exactly one audit request and subsequent control quarantine. Ten scoped
codec/buffer/clock tests and strict API all-target lint pass. Failed generated
test roots are retained on assertion failure. These are native owner proofs;
HTTP transport, actual consuming clients, expiry crossing and host qualification
remain pending and are not claimed by this intermediate slice.

## T13 · Native HTTP boundary

Route the nine terminal requests through the existing loopback Host/Origin and
actor checks. Only terminal credential hashes and private parsed bodies reach
the serial native owner. Worker queries contain static templates only; verify
its exact pure policy decision before entering the owner. Stdio and private
Broker-call constructors never acquire terminal header grants. Non-Linux
execution remains an explicit unsupported-capability refusal. Bind the owner to
the existing native runtime session identifier and recheck browser/direct actor
plus response-channel custody at each late authorization callback.

Normalize only claimed terminal errors into the unchanged closed operator
envelope outside the router body extractor, preserving no-store and coarse
allowed codes. The65536-byte body limit becomes the reference400 limit_exceeded
response; other routes retain their current behavior. This covers router, handler
and extractor replies, not Hyper parser failures before router admission.
Detected local grant-response delivery failure retires issuance; do not infer
remote revocation from an unacknowledged network response.

The first actual native HTTP run passed metadata, Observer refusal and the signed
Rust TUI25e8c159 control probe (SHA7ba1b679a86d3398936c421dc24fd1f04fdcd8a53ee3e38686d446fe1128640d):
preview, explicit enable, resize36x120, one input/output witness, disable and
detach. A later metadata read independently observed native36x120 geometry.
The client reports qualified=false, effectsVerified=false and uiVerified=false;
preserve those limits. Eleven scoped unit cases, private nine-route worker-frame
proof and strict API all-target lint pass. Repeated HTTP negatives, unchanged Go,
full48000-byte HTTP receipt, actual catalog Echo, expiry crossings and hosted
qualification remain T7 obligations, not completed claims.

## T14 · Repeatable consuming and expiry proof

Build the exact Rust client25e8c159 and unchanged Go API/c8009ca3 qualification
consumer from immutable source archives in isolated targets. Verify the unchanged
Go API tree and fixture digest, preserve failed generated roots, and check binary
identities before and after execution. Hosted source acquisition fetches only the
explicit commits; no client source or API is rewritten.

The generated Linux HTTP matrix covers all nine methods, actor/logout/source
binding, closed denials,48,000-byte accepted input with independent child receipt,
48,001-byte refusal, real backpressure quarantine without resend, explicit cursor
gap, final native EOF tail, and ordinary state privacy. A fresh normal catalog
Echo install/start proves both consumers and SQLite preservation over restart.
The unmodified60-second preview,5-minute controller and15-minute viewer deadlines
were crossed in real time: expired requests do not change ordinary state; fresh
explicit grants work on the same launch. Idle remains observational for v2.
No8-hour wall-clock, other-host, universal parser, or catalog UI claim follows.

Register a separate bounded Linux CI lane for those proofs; preserve the existing
gateway lane deadline. The full local controller invokes actual expiry only in
all scope, and contracts scope still invokes actual HTTP consumers. Product TUI
keyboard evidence is separate:07e7505 on frozen bfc0dc5e passed80x24/120x36 on the
generated Demo; it does not qualify catalog, expiry, gaps, final-tail or other hosts.

Undeclared terminal controls preserve the unchanged reference403 permission
refusal; undeclared viewer operations remain422 unsupported. Native regression
covers both classes without launching a child. Hosted gates remain pending.

## T15 · Optional actual catalog keyboard child

The generated catalog controller may invoke only the exact reviewed driver
ca4e58ba and its three pinned helper files with immutable product TUI07e7505
(dc343883). Use fixed Python arguments, private direct-admin environment, a new
0700 marked scratch and exclusive child result. Reject pin mismatch before any
process access or scratch allocation. Hold a pidfd and native image descriptor
for the actual normally started Echo process throughout the child; require no
exit and unchanged held/named image before accepting the child's receipt. The
Core controller independently requires the same available native terminal session
before/after, then performs its existing normal restart/SQLite preservation and
owned shutdown. No PID-based signalling is added by the wrapper.

Actual80x24/120x36 catalog keyboard proof passed native Echo cells, explicit input
approval and geometry readback, disable/detach, unchanged session, TUI exit and
host termios restoration. Child input-effect, Core custody, other-host and SSH
fields stay false; the original controller's process/source proofs stay separate.
The first driver wrongly assumed Echo was initially selected in a multi-service
Stack; preserve failed root and capture. The reviewed three-assertion correction
selects the exact echo-tui row before requiring its inspector and terminal heading.
This optional local immutable-product hook is not an automatic hosted UI claim;
the existing CI lane continues actual rebuilt SDK/catalog/expiry qualification.

The optional UI wrapper now retains original driver/descendant pidfds through
its deadline. Only that standalone Linux qualification process is a subreaper,
so a hard-exited driver cannot hide a newly detached child. Observe validated
ancestry/image/birth through the reviewed custody helper with typed confirmed-exit handling. On failure,
freeze the original driver before a final capture and signal only held pidfds;
require exit before closing handles. TERM/INT unwind through bounded cleanup,
and startup signal masking closes the interval before original driver capture
without changing the child's inherited signal mask. The outer Node240-second
budget exceeds the180-second driver deadline plus explicit1/5/5-second cleanup
budgets. Actual independent-session descendant trials cover deadline, SIGTERM
unwind and hard driver exit; failed fixtures are retained. No product process,
permission, host qualification or ordinary shutdown contract changes.

A failed final recapture cannot skip original-roster teardown. Always attempt
pidfd kill/drain for the already-held original handles; record capture uncertainty
separately and never label the overall roster drained when recapture is unknown.
An actual detached descendant control injects recapture failure after admission:
original handles must exit, while overall drained remains false. The local
custody helper now treats only a confirmed exited initial pidfd as OwnedExited
and skips that dead candidate; live parent/image/birth checks are unchanged.
The three frozen TUI driver dependencies remain unchanged.
