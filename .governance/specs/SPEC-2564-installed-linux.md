# Development · #2564 · Installed Linux architecture

## L1 · Native execution
Under #2384 and #2563, derive the target from the local Linux machine only.
Accept x86_64 and aarch64. Check ELF machine before executing fixtures or
images. Bind provenance, manifest host, target triple, catalog choice and
receipt scope consistently, including prior, current and rollback visits.

## L2 · Evidence
Refuse mixed targets and unsupported hosts. Run real x64 journeys and
negative controls. Require real ARM64 archives and native execution before
counting that host. No simulated receipt, publication or cutover.
