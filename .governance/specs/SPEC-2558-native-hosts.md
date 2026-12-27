# Development · #2558 · Native launcher qualification

## M1 · Host coverage
Extend #2383 candidate-only workflow to six native hosts. Match the checked
out PR head, platform, architecture, target triple, suffix and archived
image. Run locked startup tests, packaging, native owner and lifecycle on
each host. Retain the candidate with hashes and qualification documents.

## M2 · Evidence
Validate the exact matrix against the builder and the host in every job.
Do not count a cross-build, missing runner, omitted host, or developer
archive as installed release evidence. No publication or default switch.

## M3 · Native locked checkpoint evidence
Windows exclusive byte locks prevent reading an active workspace lease, workflow owner lock or
the demo custodian marker. During live refusal checks bind only these three
exact generated paths to regular, single-link, non-redirected file identity,
expected length, timestamps and continued lock contention. Require full
hashes for every other file and the stopped checkpoint. Refuse missing,
unlocked, changed or unexpected participants. No change to product locking.

## M4 · Independent failures
Run both mandatory packaged trials after a successful build, even if the
first trial fails. Preserve the first failure, skip on cancellation and
do not promote partial evidence. For a failed command stop capture only
bounded generated owner outcome facts before teardown and controlled
shutdown categories after cleanup. Do not emit environments or credentials.

## M5 · Launch failures
A valid start or restart reporting failure must fail qualification and retain
its generated fixture. Report only the requested action and a known launcher
phase from bounded stderr, including on early exit. Refuse ambiguous, unknown
or incomplete lines and do not log raw child streams or lifecycle documents.
Do not change the passing recovery stream, retry policy or success criteria.

## M6 · Physical generated gateway roots
The macOS gateway integration test must select its fresh directory beneath
the physical existing temporary parent. This mirrors launcher tests after
host failure 160866752776. Keep all production path rules and user paths
unchanged. Retain the four real owner startup and shutdown cases.
