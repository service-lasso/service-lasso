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
