# SPEC-2410 · Native local operator

Active under #2379, #2300, #2286 and #2317. SPEC-2202 R5–R7.

## O1 · Protected Broker authority

Only the supervisor of an explicitly enrolled, generated workspace can
authorize onboarding. Require the bound, live private peer from #2409.
Use fixed local selectors for runtime/auth and runtime/local-operator. No
caller-selected secret paths, no HTTP path to a raw Broker client, no
generic KV route. Use create-only compare-and-set for an absent record,
read it back and require an exact match. Preserve existing values and
policy. Reject ambiguous fields, partial credentials, drift, unknown
responses, failed reads and uncertain writes. Interrupted onboarding must
never generate replacements for an existing identity. Keep credentials out
of observation, logs, policy IPC, receipts and diagnostic errors.

## O2 · Sign-in and lifecycle

Preserve role, trusted-origin and local-only restrictions, force-SSO
semantics, first-run acknowledgement and private state ownership. Require
the previous reader to recognize native generated state. Do not weaken
ordinary token-only profiles. Bind sessions to live authority, enforce
expiry, sign-out, rotation and revocation, and refuse missing or locked
authority. No implicit adoption or projection of private fields.

## O3 · Qualification

Use only private generated identities. Prove fixed operations and malformed
responses, real catalog Broker cold and warm flows, competing creation,
interruption, acknowledgement, correct and incorrect login, observer denial,
rotation, restart and revocation. Require installed Admin automation under
#2317. Keep partial platform, browser and live migration gates open.

## O4 · Generated owner-only projections

After live enrolled Broker confirmation, publish the version-1 operator hash
file with independent salts and the reference scrypt parameters. Restrict
the one-time envelope to the same owner until explicit acknowledgement.
Never accept either file on a fresh or ordinary native root. Missing
acknowledgement on legacy data cannot imply a new reveal. For a generated
record verify the credential pair against the actual Broker before first
reveal, resumed initialization or acknowledgement. Repeated startup must
not recreate an acknowledged envelope. Commit acknowledgement before
removing plaintext, recover interrupted cleanup without re-exposure, and
retain ambiguous or foreign files without overwriting them.

## O5 · Explicit supervisor profile and login

Limit the owned-peer trial to a selected generated profile, with a private
cache and a trusted catalog. Hold the workspace lease during activation.
Keep external Broker probes and the token-only profile separate. Admit
initialization only at the direct loopback gateway under its existing strict
host and origin checks, rejecting forwarded provenance. An absent or
unsupported profile cannot enable setup. Use create-only #2409 provisioning,
confirm live authority before reporting setup, and retain an incomplete
identity for explicit recovery without recreating it. Pass private login
and first-run requests only to the supervisor, never to the policy worker.
Verify credentials and enforce acknowledged state, private response caching,
session lifetime, logout and authority drift. No automatic production rollout.

## O4 · Login decision custody

Extend #2436 to Broker-validated password and token decisions using only a
closed method and boolean result under the runtime lease. Verify the live
binding first and persist before returning to the HTTP session issuer.
Reject unsupported inputs before journaling. Require durable method and
outcome counts with no private input after both direct and Chromium logins,
restart, acknowledgement and authority drift. The generated first-run
workspace must remain eligible for setup before enrollment. Never pass
these credentials to the policy worker.
