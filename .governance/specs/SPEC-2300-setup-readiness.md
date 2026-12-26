# SPEC-2300 · Protected first-run readiness

Active · Development · #2300 under #2269/#2289 · SPEC-2202 R1/R5/R7

## S1 · Explicit generated workspace custody

Only an explicit command creating a new private workspace may record generated
origin. Bind its durable native record to the held physical root, exact admitted
path and actual OS owner. Existing roots cannot acquire this origin implicitly.
Keep ordinary native admission's refusal of reference state unchanged. A separate
enrolled profile may admit only the fixed protected Broker directory, with the
native lease held throughout. Refuse redirected, foreign, ambiguous or extra
state without rewriting it.

The new-root creator may run the closed Core Inbox and metrics factories against
the same generation-zero, empty-document lease before one atomic first commit.
Both factories must succeed; commit origin plus both producer documents together,
or no authority/document is published. Bind the exact initial producer snapshots
and initial generation in the origin proof; a matching key set is insufficient.
Fresh/enrollment admission verifies that proof before effects. Reads never
initialize, promote or backfill a producer. Subsequent initialized producer
evolution uses its own reviewed schema and epoch fences.

## S2 · Protected initialization and enrollment

Consume #2306's validated redacted credential/store presence and opaque metadata
commitment. Both absent with successful inspection means fresh. A partial,
malformed, untrusted or unreadable identity/store is an error, never fresh.
Before explicit enrollment, require a genuine private Broker availability probe
bound to the same protected API credential and transport. Persist explicit
authority and the metadata commitment after revalidation; a metadata match or
HTTP 200 alone never grants adoption. Revalidate on every reopen/read. Ordinary
atomic replacement preserving the validated logical identity is allowed;
different identity requires explicit refusal, never automatic re-enrollment.

Before initialization, reject direct service mutations and runtime-wide start,
reload and startup-preference changes at the Core boundary as well as HTTP.
Listener/startup inspection, empty StopAll and owned shutdown must preserve the
exact first vector. A public HTTP method gate cannot substitute for Core admission.

The private runtime consumer may revalidate an explicitly initialized workspace's
exact protected probe target/token through a read-only binding check. Fresh,
unconfirmed, redirected or drifted identity must fail. The check returns no
credentials or adoption capability, writes no state, and does not prove current
Broker availability or integrity; the consumer must still perform its genuine
private status and capability checks before effects.

## S3 · Public HTTP projection

GET /api/setup/status is public only after ordinary host/origin/header ambiguity
checks. Preserve the reference setup wrapper and contract version, omit host
paths, credentials, private transport and enrollment commitments, and prevent
caching. Initialized but unavailable/locked state must remain initialized and
must not offer bootstrap. Fresh status may report setup_required, but bootstrap
must fail closed until actual native provisioning is implemented and proven.
Do not imply local or remote bootstrap availability while that dependency is
absent. Unsupported or drifted state returns a fixed safe unavailable error.
Public runtime/security and security-wrapper reads must project the same
supervisor-validated first-run policy as setup status in the explicit Broker
profile. A drifted setup source is unavailable, not an initialized token-only
fallback. Preserve the ordinary token-only profile and route role decisions.
Authentication/session behavior remains governed by its own routes.
Project the nonempty OS account name from the actual OS API, never USER/USERNAME
or an invented label. Bound and cache that lookup; failure returns unavailable.
An OS display name does not imply configured vault local-operator authentication.

## S4 · Meaningful qualification

Automatically generate private disposable roots and credentials, use the pinned
real Broker producer and protected reference identity format, then exercise fresh,
initialized, locked/unavailable, restart, malformed/partial, redirected, foreign,
wrong probe binding and identity-drift cases. Prove failed enrollment never gains
authority. Exercise packaged Admin through real Chromium once prerequisites
support its complete setup/sign-in/inventory/revocation/restart journey. Retain
failures and unconfirmed shutdown evidence. No host operator data or live
credentials. #2300, #2269 and full qualification stay open/failing for unproven
bootstrap, provider authentication and packaged-client journeys.

## S2a · Live startup fence

A protected consumer validates its exact probe inputs against the leased private
identity before contacting the peer. Check ready/key-available on the genuine
bounded client and recheck the binding before replaying desired state, starting
an autostart target or admitting a new effect. A stopped peer cannot turn
initialized state into fresh state. A failed startup probe preserves the saved
selection and does not apply startup. Prove with a real guarded autostart
selection, private peer interruption and subsequent recovery.
