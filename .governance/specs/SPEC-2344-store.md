# Local certificate store rollback rehearsal (#2344)

Active under SPEC-2202 R5–R7 and #2285. Generate the Linux catalog provider’s root and client material only in a private generated CAROOT. Never install trust. Validate CA, key, leaf and PFX correspondence with standard readers and reject inconsistent or permissive material. Exercise fresh issuance after transfer and previous-owner reuse after rollback while preserving the original authority and backup.

Use an unattended controller with pinned native catalog acquisition, fixed
generated paths, no caller-selected workspace and no ambient credentials.
Require clean shutdown before copying. Verify stopped data before and after
copying and exercise refusal paths. Report only bounded machine-readable
results. Never publish raw material, adopt live data or change defaults.
Keep full migration qualification blocked pending integrated evidence.
