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
