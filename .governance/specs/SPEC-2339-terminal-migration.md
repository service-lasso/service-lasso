# Stopped Echo TUI database handover (#2339)

Active under #2285, #2209 and SPEC-2202 R7. Linux generated fixture only.
Exercise the actual pinned Echo terminal with a private PTY before and after
the native supervisor. Use separate isolated source, backup, native and return
directories. Require the configured echo-tui data binding and stopped native
workspace, exclusive SQLite snapshot, unchanged source, matching original
backup and strictly appended events. Refuse conflicting targets, service
mixups and a live lease. Recover accepted writes to a new previous-reader
directory. Retain state observations outside launch authority. Never copy
a screen, previous PID or a live database into an active workspace.
No real data, release, adoption, or claim of arbitrary service-data parity.

The generated controller enrolls an identity-bound fixture custody file before
any writer launch. All controlled prior and native owners, transfers and the
returned reader serialize through this custody. A durable writer claim precedes
launch and is retired only after the owning controller has witnessed child/tree
exit. Missing or substituted enrollment and surviving claims fail closed; abrupt
controller death cannot silently release the claim while a child may survive.
Prove refusal against a live idle prior TUI, a live native owner and an orphaned
claim after actual controller death. This protocol does not detect unmanaged
writers or authorize migration of arbitrary existing workspaces.
