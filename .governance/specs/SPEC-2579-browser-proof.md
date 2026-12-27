# Development · #2579 · Browser and discovery evidence

## B1 · Exact successful journeys
Under #2245, #2283 and #2379 the full controller must require all public
discovery cases, both operator login and provisioning with actual Chromium,
and the independent token session, logout, expiry, origin and role checks.
Require bounded unique closed records after successful teardown. Compare
the native participant hashes before and after. Do not emit child documents,
credentials or user data. Reject silent zero exits, duplicate or extra
records, substitutions and participant drift. Keep test tooling outside
the product and preserve standalone browser behavior.

## B2 · Automated verification
Test altered and missing evidence and real generated Linux execution.
Never substitute these journeys for the installed Admin package,
trusted ingress, provider login, host qualification or release authorization.

## B3 · Controller regression gate
Include the browser evidence tests and all existing controller regression
modules in the Linux packaged checks. Require the browser module to be
present. Correct the stale #2547 selection assertion for #2572 by binding
the named slow-response test alongside the other exact mandatory cases.
Do not remove any required journey or relax ignored-test checks.
