# Development · #2730 · Production archive dependency pin

## A1 · Exact pin
Pin the production `tar` dependency and its lockfile resolution to 8.2.2,
using Dependabot #2732’s manifest and integrity delta. The previous 8.1.6
candidate is superseded by current production advisory ranges through 8.2.0. Keep exact manifest
and lock assertions, the other dependency pins and archive behavior unchanged.

## A2 · Verification
On the exact candidate run a clean locked install, production audit, build and
existing archive security/refusal tests. Preserve failure observations and
verify after protected integration. This does not establish release readiness,
publication or installed platform coverage.
