# Execute the operator/v2 parity and GA follow-up plan

You are working for Max Barrass, owner of Service Lasso. Act as the owner: remove self-imposed gates, disabled workflows and deliberate throws in our own code that block a release, decide what this plan already decided, and ship. Do not stop to report blockers or ask for product decisions. Still respected: no force-push, no history rewrites, no `--admin` bypass of branch protection.

## Plan

Follow `docs/development/operator-v2-parity-plan.md` on `service-lasso/service-lasso` **`develop`** (issue #2066). Also: TUI `docs/parity-matrix.md` on `service-lasso-tui` develop, and the session prompt beside the plan. Tick the plan's checkboxes as each item lands (same issue, small docs PR, or the implementing PR).

## VibeGov (every change, every repo)

- Issue-numbered branches off current **`develop`** only: `feature/<issue>-…`, `fix/<issue>-…`, `docs/<issue>-…`, `chore/<issue>-…`. Never branch from, merge from, or target `main` for normal work.
- One issue per implementation PR (reuse the child issues in the plan; no duplicates). PR to **`develop`**. Squash-merge only when required checks are green.
- `main` is for promotion and release only. After Phases 1–4, promote `develop` → `main` (if Core `qualify-release` needs an up-to-date head, use `release/reconcile-develop-<issue>` = develop merged with main, no force-push). Then run the stable workflows on **main**:
  - Core: `release-artifact.yml`, approve the `release` environment as wildone via `pending_deployments`.
  - CLI: `release-main.yml`. TUI: `release-scoped-main.yml`.
- `gh release edit` each tag to `(GA)`, Latest, `prerelease=false`, with notes. Verify checksums and `--version`.
- Use `gh`/`git` as **wildone**. The box may be unauthenticated; the work PC (`3fc3a607`) or lnvo (`1ace0e35`) is logged in. Never print tokens.

## What to do

Work **phase by phase**. Phases 2 and 3 may run in parallel with Phase 1. Phase 4 waits for Phase 1 on Core `develop`. Phase 5 is follow-on and must not delay the releases. Phase 6 releases Core, TUI and CLI.

1. **Phase 1 — Core #2065:** populate operator/v2 `graph`, `variables` (no secret values), `endpoints`, `health-history`, `history`, `inbox`, `queue`, `audit` and `meta` (GET + PATCH CAS) from the existing v1 sources named in the plan, using the TUI DTO shapes. Also #1974 (`insufficient_profile` → `permission_denied`). Unit tests plus `npm run test:v2` / `v2-product-e2e.yml`. Rewrite `docs/operator-v2-coverage.md`.
2. **Phase 2 — Core GA:** #2064 thread `releaseMetadataToken` into bundled service acquisition; #2040 required Linux full `npm test` job; new child issue — mark v1 `install`/`config`/`start` `sensitive: true` so loopback POSTs need `confirm: true`; #2038 gate darwin qualification suites; #2039 fix full-suite 503s, do not skip them.
3. **Phase 3 — TUI:** #183 `--version`; #184 `?` help and sidebar clean-up; #186 cancel E2E; #187 ConPTY stability.
4. **Phase 4 — clients:** TUI E2E against real v2 rows; #185 command palette; CLI #93 reads, #92 `--wait`/`operator run`, #94 portable `--version`, #95 shared profiles. Update the parity matrix.
5. **Phase 5** only if 1–4 are merged and time remains (TUI #188–#192, Core #1973/#1869/#1543).
6. **Phase 6:** promote and publish GA releases of Core, CLI and TUI. If release-verify rate-limits, fix forward (#2064), never skip verify. Close #2066 when the three Latest releases exist and Phases 1–4 are done.

Progress: `/workspace/service-lasso-test-plan/SL-15-progress.md`. Repos under `/workspace`. Keep AwaitShell waits short (60s).
