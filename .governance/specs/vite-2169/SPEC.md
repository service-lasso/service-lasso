## Problem
Release Qualification 50565241677 fails tooling audit GHSA-p4f5-76q4-ffq7: lockfile Vite 8.3.4 is vulnerable. Dependabot #2165 supplies official Vite 8.4.4 and its dependency closure and necessarily changes source-map-js 1.2.2 to 1.3.0, breaking the protected six-tooling-root exact-version assertion (Linux job 153793680868).

## Scope and acceptance
SPEC-VITE-1: reuse the official Vite 8.4.4 patch and necessary closure from #2165 on current develop, update the exact source-map-js assertion to 1.3.0 while preserving every behavior assertion; assert every Vite lock copy is 8.4.4. No bot branch writes, runtime behavior, release or deployment changes.
SPEC-VITE-2: clean npm ci, targeted tooling/dependency regressions and natural tooling audit pass; exact candidate distinct review and required checks precede normal develop merge. Preserve historical failures and report limits; verify merged lock/tests and clean owned checkout disposition.

Dependency proof: omitting the source-map-js upgrade fails npm ci EUSAGE: lock 1.2.2 does not satisfy ^1.3.0 required by Vite nested PostCSS8.5.35. Updating the protected exact-version assertion records the official required release identity; mapping round-trip and invalid-offset rejection proofs remain unchanged.
