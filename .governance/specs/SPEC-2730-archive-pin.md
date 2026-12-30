# Development · #2730 · Production archive dependency pin

## A1 · Exact pin
Pin the production `tar` dependency and its lockfile resolution to 8.2.2,
using Dependabot #2732’s manifest and integrity delta. The previous 8.1.6
candidate is superseded by current production advisory ranges through 8.2.0. Keep exact manifest
and lock assertions, unrelated production pins and archive behavior unchanged.
Documentation tooling changes are separately bounded by A3.

## A2 · Verification
On the exact candidate run a clean locked install, production audit, build and
existing archive security/refusal tests. Preserve failure observations and
verify after protected integration. This does not establish release readiness,
publication or installed platform coverage.

## A3 · Documentation tooling prerequisite (#2733)
Resolve the current high-severity documentation tooling audit finding through a
maintained, compatible dependency solution. Preserve both audit policies and
all existing documentation consumers; do not suppress advisories or force a
downgrade. The candidate must pass a clean locked installation, production and
tooling audits, real Docusaurus static generation and Mermaid browser consumer
qualification, archive security/refusal tests, independent review and exact
postmerge verification. Record failures and any unavailable upstream fix.
