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
