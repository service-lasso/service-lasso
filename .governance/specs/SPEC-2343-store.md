# OpenObserve local disk rollback rehearsal (#2343)

Active under SPEC-2202 R5–R7 and #2285. Exercise the catalog Linux OpenObserve in local disk mode. Ingest and query distinct generated records before and after stopped transfer. Verify both via the old executable on a separate returned copy. Bound tree size and depth, reject links and concurrent changes, keep the original and backup sealed, and refuse drift or partial destinations.

Use an unattended controller with pinned native catalog acquisition, fixed
generated paths, no caller-selected workspace and no ambient credentials.
Require clean shutdown before copying. Verify stopped data before and after
copying and exercise refusal paths. Report only bounded machine-readable
results. Never publish raw material, adopt live data or change defaults.
Keep full migration qualification blocked pending integrated evidence.
