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
