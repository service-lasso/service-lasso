# Development · #2463 · Fixture-owned command-query lifetime observation

## F1 · Controlled native observation
On native Windows, compile the unmodified shipped inspector source with a test-only driver. The driver owns the child it creates, obtains a query-limited handle only for that child, and observes the real command-line query while the child is acknowledged live and after a controlled exit has completed. Retain the original query implementation and fail-closed behavior. Never open an unrelated process, change privileges, modify the shipped helper, or treat an injected result as native evidence. A missing natural partial-copy is unobserved, not a pass for the underlying defect.

## F2 · Privacy, bounds and evidence
Emit only closed aggregate result categories; no process identifiers, paths, command lines, environment or arbitrary native output. Use bounded child startup, exit and overall execution; cleanup the owned child and handles on failure. Verify the observer separately and record exact source identity, platform, outcomes and limitations. This experiment is not product qualification, does not reproduce historical failure by assertion, and does not change production deadlines, admission, or cleanup. Distinct review precedes hosted execution.
