# Development · #2540 · Supervised diagnostics

## C1 · Guarded projection
Under #2272 and #2379 use the existing gateway and API worker for GET
/api/diagnostics/bundle. Require current administrator policy and binding
before resolving an exact optional serviceId. Never pass selectors, raw
logs or bundle fields to the worker. Bound the service count and response.
Expose allowlisted measured lifecycle, dependency, update and recovery facts.
Use #2539 and operator filtering on complete current output only. Do not
synthesize legacy paths, file history or health regression. Identify missing
coverage explicitly. Persist a success observation through the existing
Inbox source before release. Keep existing readers and storage schema.

## C2 · Proof
Exercise real isolated workers, selected and baseline requests, unauthorized
and malformed selectors, output, durable observation and restart. Retain
the broader diagnostics gate for archived files and reference coverage.
No activation, release, trust expansion or live state.
