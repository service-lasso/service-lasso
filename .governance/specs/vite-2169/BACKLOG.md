# #2169 delivery backlog

- in_progress SPEC-VITE-1: Vite 8.4.4 and necessary closure, source-map-js 1.3.0 required by Vite nested PostCSS ^8.5.35; retain exact-version and behavioral tests; add exact Vite identity proof.
- todo SPEC-VITE-2: clean installation, targeted regressions, natural audits, distinct review, required CI, normal develop merge and postmerge disposition.

Historical failures remain Release Qualification 50565241677 and Dependabot #2165 Linux full npm test job 153793680868. This lane owns dependency repair only, with no release/publication authority.

Dependency proof: omitting the source-map-js upgrade fails npm ci EUSAGE: lock 1.2.2 does not satisfy ^1.3.0 required by Vite nested PostCSS8.5.35. Updating the protected exact-version assertion records the official required release identity; mapping round-trip and invalid-offset rejection proofs remain unchanged.
