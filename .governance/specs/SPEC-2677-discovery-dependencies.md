# #2677 · Dependency discovery

## D1 · Public capability contract
Under #2248 and SPEC-2283 P2, publish exactly one dependencies group
matching the reference read-only graph route when dependencyGraph is true.
Do not advertise mutation, alter other features, grant permissions or add
new paths. Use the reference label, method, prefix and mutating fields.

## D2 · Behavioral proof
Compare isolated reference and native discovery and exercise the real
collection, reverse graph, role and malformed-selector checks. Require
failure before correction, successful locked tests and lint, independent
review and protected develop checks. No deployment or release.
