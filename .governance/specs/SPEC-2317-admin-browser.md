# Catalog Admin browser automation #2317

Active under #2289, #2253 and SPEC-2202 R5–R7. Use the real catalog UI
from a pinned verified release, an explicitly identified native-session
proxy, isolated Linux Chromium, disposable protected Broker, and a real Rust
gateway. Exercise visible token login, dashboard data, observer denial,
revocation, relaunch and supervised cleanup. Test wrong credentials and
missing session separately. Persist evidence of endpoint results without
tokens or workspace details. Fail the full run for missing routes, unknown
assets or an unpublished proxy. Distinguish source-only tests from installed
acceptance. No publication, new default or real workspace access.

Run both the original fresh browser journey and an independent populated
workspace through the same verified UI and proxy. In the populated trial,
require the authenticated metrics source to be unavailable before any effect
under SPEC-2318 MET-1. Use only the disposable demo declaration from #2300.
Require one real authorized start and stop and read back the durable launch,
stop and running state before login and after restart. Both populated logins
must observe every required endpoint. Preserve the fresh endpoint gaps and
the independent release qualification condition. Never infer that a staged
build has been published or that the pristine API is fully compatible.

With #2436 the first audited login can initialize a proven pristine producer.
Check the fresh producer before login and verify a stable native epoch with
zero launches and stops after both rendered logins. For the populated pair
also verify the original epoch and counts after login. A successful HTTP
status alone cannot establish provenance. Keep qualification gated on the
installed release and its own rendered browser traffic.

The browser trial must read back accepted and denied login audit counts from
the generated workspace after each journey, and verify the first counts survive
the gateway restart. After logout it must render a new login and verify a fresh
session. Failure receipts contain only fixed steps, error classes and route/status
pairs; credentials and private workspace details are excluded.
