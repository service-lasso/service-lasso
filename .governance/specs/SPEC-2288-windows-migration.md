# Windows migration rehearsal #2288

Active under #2209 and SPEC-2202 R5–R7. Run the #2247 production-format
rehearsal on Windows and Linux with actual reference writers, native lease,
gateway and custodian. Create private generated roots before writing data.
Windows uses a protected inheritable current-user DACL, real executable
extensions, file URL module imports, and rejects reparse points and linked
files. Test redirection without requiring symlink creation privileges.
Require the same lock, corruption, process interruption, accepted-write,
restore and refusal evidence on both hosts. Format checks and cross-builds
cannot qualify a host. No live workspace, release or migration authority.
