# SPEC-2424 · Native qualification release metadata

Active under #2424 #2379 #2384. Hosted Linux packaged proof on #2407
reported RateLimited HTTP 403 at the real catalog client acquisition step.

## M1 · Bounded authority

Keep Installer::new anonymous. Add an explicit, opt-in qualification path
only for the exact public pinned CLI and TUI GitHub release-by-tag routes.
Require HTTPS, exact authority, no redirects, no inherited credentials, no
query or fragments, and bounded redacted transport errors. Never attach
authorization to checksums, assets, redirects, general catalog sources,
other hosts, service commands, build steps or offline paths.

## M2 · Unchanged proof

Use only the read-only job token at the isolated operator acquisition step.
Preserve anonymous behavior when absent. Keep tag, draft, asset, checksum,
inventory and cold-to-offline proof unchanged. Preserve the real CLI, TUI
and Echo journeys. Do not mask rate limits or use synthetic release records.
Verify exact destination constraints with disposable test values, transport
and workflow regressions and actual acquisition. No production credential
enrollment, release change or GA claim.
