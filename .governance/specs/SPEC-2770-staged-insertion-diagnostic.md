# SPEC-2770-SI: held-relative inert rename diagnostic

Active / Development, generated-only prerequisite for #2770. This supplements
SPEC-2770-WP and does not authorize product behavior, migration or release.

The existing WP-6 branch `f4b934e5b8e35b393b5dd1d279c6f84256eb5850`
ran on both Windows hosts in run 52957009032. Both stopped at the ordinary
collision control with invalid-parameter; held identities were revalidated and
attempted-root cleanup verified. Preserve those receipts and fixtures. This
observation does not establish why the call failed or whether staging insertion
is possible.

SI-1. Before testing a strict final parent, independently compare the documented
Win32 FILE_RENAME_INFO and native FILE_RENAME_INFORMATION single-component,
held-directory-relative no-replace operations in fresh ordinary owned directories
on hosted ephemeral Windows x64 and ARM64. Use separately generated source and
collision files per case; retain original no-follow DELETE-capable handles,
verify exact held/named identity, type, single-link state, bounded bytes and
namespace before and after. Vary only the specified call form; never substitute
an absolute path, replace a destination, alter host policy or adopt an existing
object. Treat unexpected success in the collision case as failure and revalidate
both original handles and contents before any cleanup. Document buffer layouts,
lengths and zero termination against the platform declarations; do not report
raw paths, identities, tokens or errors.

SI-2. Capture fixed call outcomes (success, collision, access-denied,
sharing-violation, invalid-parameter, other), case start/completion and verified
or uncertain cleanup separately. On any ambiguity retain the generated fixture;
only dispose positively identified, owned objects through their original handles,
verify empty parents and absence, and never recursively delete a replacement.
A call returning invalid-parameter is not proof of destination collision. Run no
image, mapping, executable or user data. Native trials require independent review
of the exact spec and implementation before execution.

SI-3. Only a successful ordinary held-relative collision and absent-target control
may justify a separately reviewed strict-parent experiment. Any successful result
is bounded API behavior only: it does not establish staging immutability, an absence
of older writers, image/loader custody, Windows client execution or installation
qualification. Preserve prior failures; no retry until success or inference of a
historical cause. No separate workspace substitutes for same-root qualification.

References: Microsoft FILE_RENAME_INFO and FILE_RENAME_INFORMATION API documentation.
