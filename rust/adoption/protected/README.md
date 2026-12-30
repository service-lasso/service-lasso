# Protected handover generation and preflight

Development #2286 / SPEC-2286 R1–R4. This Linux x64 rehearsal generates every
workspace and credential itself. It accepts trusted absolute native binaries and
the exact production Broker peer; it never accepts a source workspace.

```sh
npm ci
npm run build
export CARGO_TARGET_DIR=/absolute/owned/build-output
cargo build --locked --manifest-path rust/adoption/protected/Cargo.toml
cargo build --locked --manifest-path rust/process/Cargo.toml --bins
cargo build --locked --manifest-path rust/api/Cargo.toml --bins
node rust/adoption/protected/run.mjs "$CARGO_TARGET_DIR/debug" /absolute/verified/secretsbroker --focused
```

The peer is release `2026.10.15-3590178`. Linux archive SHA-256 is
`5827a621bca6173d2d578e1acf9a4f074fc836bc5c89e73a15aedbf259124614`;
extracted binary SHA-256 is
`555c23a6f0925e34351e797f414c3a58db67aaa889a4c7462de8b000dcd2bf9a`.
The focused workflow acquires and checks both bounds automatically. The reference
build defaults to this checkout's `dist`; an explicit `LASSO_REFERENCE_BUILD_ROOT`
is available for separately identified local reference builds.

Actual reference protected writers/readers produce runtime credentials, hashed
local auth, operation/idempotency receipts and recovery history. The production
Broker initializes its own store and is probed through private Unix IPC. Real
reference HTTP preview/confirmation/execute appends once through the compiled
native process fixture; same-key replay returns the existing operation without a
second append. The previous local token is denied by actual login. A separate
reference operation owner is killed at the actual durable-claim fault hook before
leaf dispatch, leaving a genuine active/uncertain claim.

All generated reference owners stop before native inspection. The controller
redirects host registries, HOME and XDG into its private root before importing
reference modules. It tightens only generated file/directory permissions after
writers stop. Rust takes an actual native OS lease, checks fixed inventory,
private file ownership, no-follow/hardlink safety, known schema presence, complete mandatory member inventory and exact
original hashes, and returns counts only. Negative trials cover changed,
foreign-readable and redirected inputs, real legacy lock contention, native lease
contention and abrupt-owner reopen. The ordinary gateway must refuse this
unadmitted protected legacy workspace; fixture markers grant no adoption power.

This is focused **generation/preflight**, not protected migration qualification.
Full invocation without `--focused` runs the same checks, emits `qualification:false`
and exits nonzero with exact remaining groups. #2286 remains open: actual native
protected legacy adoption, authorization/revocation translation, receipt/replay
translation, protected restore/interruption recovery and Windows execution are
unproved. #2300 admits newly created supervised roots; it does not itself authorize
these existing reference records. No raw protected document is placed in native
journal state or evidence. Reports contain only public binary/selected reference-module hashes, Node version,
counts and closed check names. Every required member omission is independently
refused; the map must equal the complete supported file inventory, including
effects, confirmations, action/recovery history and receipts.

Successful focused roots and owned sockets are removed; failed/full-unqualified
roots are retained privately and their local path is printed for the owner.
Never upload these private roots as CI artifacts. Hosted disposable roots are
retired with their runner. Live cutover, host trust changes, release and publication
remain unauthorized.

The generated operator trial (#2490, #2577) uses the stopped Rust helper to
stage selected non-Broker files under both exclusions and rejects the original
root as a replay source. The test kills the writer before publication, rejects
changed content, links and an occupied destination, and resumes only a complete
verified stage. Rust publishes the independent private copy by exclusive rename.
The previous reader checks all returned bytes before using that copy. The previous HTTP owner refuses a
relocated execute with an idempotency conflict. Its original receipt remains
readable and the effect unchanged. A fresh confirmed append succeeds once and
returns the same identity after another restart. The interrupted restart claim
stays detached until the previous operation owner's injected clock reaches
expiry. That owner records interruption without dispatch. This does not grant
native adoption, promise indefinite retention or start a live Broker on a copy.

#2545 adds a generated-record lookup under the native lease. Exact private
requests are supplied over bounded stdin. A matching completed or interrupted
claim and a conflict all return dispatch=false. The rehearsal compares claims
before and after the snapshot, exercises sixteen rehashed contradictions and
checks the original once-only effect. It grants no runtime credential, import,
dispatch or production rollback authority. The two fingerprints in the durable
claim and the guarded receipt describe different reference request shapes.
