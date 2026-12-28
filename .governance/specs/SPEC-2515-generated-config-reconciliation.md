# SPEC-2515 · Generated configuration reconciliation

Active Development under #2515 and #2379. This first independently reviewable
slice covers G16 and G17 only. The numbering follows the private integration
specification. The remaining reader fence, ledger, selected endpoint, recovery
and health trials stay outside this slice. There is no production entry point.
Use the existing Config renderer with private temporary directories only.

G16. The first descriptor writer foundation is Linux x64 and test-only. It writes
actual Config-rendered bytes into a fresh 0700 descriptor-relative stage, holds
regular single-link 0600 files, records only ordered path/size/hash/physical stamps,
syncs directory ancestry and uses exclusive renameat2 publication. Verify every
held/named directory and file again, including data/.state. Receipt-only limits
are 512-byte paths and 256 unique generated parent directories, in addition to
existing Config byte/file limits. Denial happens before an accepted path changes.

Five real filesystem controls prove literal rendered output, fact privacy,
exclusive no-clobber, named directory replacement/symlink refusal, in-place
same/growing/shrinking writes and redirected absolute ancestors. Retain failed
roots on assertion failure. The module is cfg(test) only: normal configure/start,
Runtime ledger, persisted adoption, recovery and reconciliation are unchanged.
G13–G15 durable writer/claim integration and actual crash recovery remain open.

G17. Before any later activation, recheck directory owner/privacy and the exact
immediate entry set as well as held identity. Bound directory enumeration by
the expected set, reject special permission bits, and compare directory stamps
across the entire verification. A successful rename followed by any unconfirmed
sync/check remains explicitly ambiguous, retains its generated refusal evidence,
and cannot be published a second time. Eight descriptor controls now include
wrong privacy, unexpected entries and an injected actual post-rename failure.
The fixture explicitly creates 0700 parents under any developer umask; admission
is never relaxed to accommodate group-writable test directories. This remains
cfg(test) only, without Runtime/state activation or a durable writer claim.
