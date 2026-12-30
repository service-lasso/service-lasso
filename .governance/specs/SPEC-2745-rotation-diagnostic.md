# SPEC-2745 · Closed rotation failure observation

Development #2745 investigates a Windows rotation execute response of 503 in
the existing real lifecycle rollback fixture. The original status, readiness,
rollback, no-leak assertions and all deadlines remain authoritative. The
observed response did not include retained phase or failure evidence; its cause
and any relationship to #2463 remain unknown.

## D1 · Bounded failure projection

Only when the existing fixture receives a non-200 execute response, project its
already-read bounded body, existing in-memory Broker call sequence and existing
lifecycle trace into a closed set of response-shape, failure-code, operation
phase/outcome and lifecycle phase/status categories. Unknown, malformed,
oversized or absent data stays `unavailable` or `other`. Do not print arbitrary
messages, request/response bodies, values, paths, identifiers or trace metadata.
No additional HTTP request, process open, file read, retry, deadline extension,
product helper change or alteration to the normal success path is authorized.
Attach the projection only to the unchanged original status assertion.
Report terminal outcome separately from the most recent allowlisted non-terminal
failed or blocked trace phase; scan only a fixed-size tail and explicitly mark
truncated coverage. A terminal event must not hide the underlying phase.

## D2 · Meaningful proof and unresolved cause

Exercise known error/blocked/unknown shapes, invalid and oversize payloads,
unrecognized codes, Broker sequences, lifecycle trace controls and injected
private-looking data in deterministic unit tests. The projection must neither
change the original assertion outcome nor leak inputs. Run the real existing
fixture on Linux and on Windows with its original readiness, rollback and
no-leak assertions; keep native failures and unknown cleanup visible. A
controlled failure-path projection test is evidence of instrumentation only.
A passing run or historical 503 alone does not establish its cause, repair,
rollback completion, relationship to #2463, or completion of #2745. Further
changes require the observed evidence and a scoped spec update.
