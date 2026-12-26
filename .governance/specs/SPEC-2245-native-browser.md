# SPEC-2245 · Disposable native browser authentication

Status: Active · Development · issue #2245 · parent SPEC-2202 R5 / #2207.

## Intent and boundary
Automate a real disposable browser against the native loopback gateway without
manual browser setup, external identity providers, real credentials or profiles.
The actual reference local-token journey is POST `/api/runtime/auth/local` with
`{method:"token",token}`; its response contains an opaque `session.kind` and
`session.token`, used in an explicit authentication header. The reference default
lifetime is 12 hours (`LOCAL_OPERATOR_SESSION_TTL_MS`). Browser proof uses a test
fixture page; this does not claim shipping the separate Admin application.

## Acceptance
- B1: Native token sign-in returns an opaque local-token session, independent of
  the enrolled credential, with no-store. Wrong credentials and malformed bodies
  fail closed. Existing native admin and observer enrollment supplies roles.
- B2: Sessions preserve that role for authenticated reads and permission denials,
  expire after an absolute 12-hour default lifetime, and revoke immediately via
  POST `/api/runtime/auth/logout`. A bounded optional
  `LASSO_BROWSER_SESSION_TTL_SECONDS` (1..43200) only shortens lifetime.
  At most 64 unexpired sessions reside in process memory as hashes; restart
  invalidates them. No cookies, persistence or provider sessions are introduced.
- B3: Only exact listener Host and absent or exact `http://127.0.0.1:<port>`
  Origin are admitted. Duplicate/foreign/null origins fail closed. No CORS
  permission or remote bind is added. MCP remains explicit service identity only.
- B4: `node rust/api/tests/browser/run.mjs ABSOLUTE_BIN_DIR` automatically
  provisions pinned test-only Playwright Chromium, launches an isolated headless
  profile, and proves sign-in, wrong sign-in, reads, denial, expiry, logout,
  cross-origin refusal and no credential/session leakage into browser fixtures.
  Dedicated CI runs actual browser and native gateway plus native unit tests.

## Limits
Password, Broker first-run onboarding, SSO and provider lifecycle are separate
contracts and remain unimplemented in this bounded token-enrolled gateway.
No release, publication, live cutover or semantic adoption is claimed.

## Development evidence
Linux source proof: native process/API binaries build with locked dependencies;
API clippy with all targets and `-D warnings`; API/gateway tests (7 passed);
actual automatically downloaded Chromium 161 / Playwright 1.66.1 completed B1–B4
with gateway PATH empty, synthetic admin/observer identities and private temporary
browser binaries/profile/workspace removed in finally cleanup. Browser install
initially failed on Ubuntu 26 with Playwright 1.57; current pinned tooling resolves
that compatibility failure. This is source/browser proof, not installed-platform,
external SSO or release qualification. Exact candidate review/CI/postmerge evidence
is recorded in issue #2245 and its linked PR.
