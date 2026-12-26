# Development · #2510 · Configuration reader proofs

## H1 · Two separate roots

Keep the authenticated peer isolation test and require an independent older
gateway to reject its audit generation before serving and preserve both
stores byte for byte. A separate root with no peer login must prove an
actual prior read of the restored hash and all four backups. Require
candidate restart and exact replay on each root. Keep unsupported writer
and production adoption gates open.

## H2 · Automation

Exercise the #2412 harness against combined #2379 binaries. Pin and verify
prior reader identity in the combined controller. Fail missing, malformed
or partial evidence. Include scalar and diff tests. No live roots or release.
