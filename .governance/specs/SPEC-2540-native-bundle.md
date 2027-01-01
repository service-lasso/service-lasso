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

## C3 · Integration dependency
The bounded projection and redaction implementation is owned by #2539 and must
land independently before this endpoint is qualified. Reconcile only the
supervisor/API route, current measured sources, durable Inbox observation and
real generated fixture. The #2675 HTTP proof consumes this canonical fixture
and requires a newly built, verified Core archive after integration; preserve
its observed pre-fix 404. No live workspace, release or unrelated diagnostics
coverage follows.

The canonical bundle proof polls the current-log HTTP route before checking
measured capture, so #2480 gateway integration must also land independently.
Sequence the shared gateway wiring after its develop landing.

The canonical proof also reads the durable v2 Inbox rows after restart; #2430
owns that gateway route and must land before a complete proof. A provisional
private integration of #2539 and #2480 reached the final row read after the
restart unread count passed, then received 404 for the absent route. This is
partial evidence, not a passing bundle qualification.
A subsequent private, unmerged combination of #2539 at 30f4438c, #2480 at
7a496556 and #2430 at d7905b79 with provisional bundle wiring passed the
canonical generated fixture (two observations, reopen, nine refusals). This
is integration evidence only: each dependency must still land, the formal
candidate must be reviewed and checked, and #2675 requires its verified archive.

A later Linux x64 source-only composition recorded the same canonical bundle
result with the current individual dependency candidates, alongside the
#2675 comparison and continuity controls. Its separately retained input and
combined receipt SHA-256 values are respectively
`e874dcf0cf8987f9ca2756a05a4d908af2f8237f2511ab0fc0408b9ab10dd3dc` and
`5e9559b8189af5a7f6d742cee1411d8d059613bb29ac9edb2f1a9e22ae976965`.
The composition is unmerged, has no installed archive, and does not waive the
independent landings, formal candidate proof or hosted checks.
