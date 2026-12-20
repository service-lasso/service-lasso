## Problem
Release Qualification 50565241677 fails tooling audit GHSA-p4f5-76q4-ffq7: lockfile Vite 8.3.4 is vulnerable. Dependabot #2165 supplies official Vite 8.4.4 and its dependency closure but also changes source-map-js 1.2.2 to 1.3.0, breaking the protected six-tooling-root exact-version assertion (Linux job 153793680868).

## Scope and acceptance
SPEC-VITE-1: reuse the official Vite 8.4.4 patch and necessary closure from #2165 on current develop, preserve unrelated source-map-js 1.2.2 and all existing protected assertions; assert every Vite lock copy is 8.4.4. No bot branch writes, runtime behavior, release or deployment changes.
SPEC-VITE-2: clean npm ci, targeted tooling/dependency regressions and natural tooling audit pass; exact candidate distinct review and required checks precede normal develop merge. Preserve historical failures and report limits; verify merged lock/tests and clean owned checkout disposition.
