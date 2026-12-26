# Installed Admin qualification (#2336)

Active under #2253 and SPEC-2202 R5–R7. Bind full acceptance to the
#2317 controller on Linux. The installed receipt must come from the
bounded local child process in #2324. Require a successful exit, explicit
installed mode, the exact selected release and archive digest, nonempty
proxy and UI SHA-256 digests, and two fresh and two populated launches.
Each pair must observe successful restart and sign-out revocation. Each
launch must verify dashboard, observer refusal, rejected invalid login
and all ten fixed dashboard routes with no missing or duplicate result.
Reject staged, partial, unknown, stale, malformed or failed inputs without
forwarding untrusted fields. Test the validator independently, then wire
it to the combined controller after #2317 and #2324. Retain the genuine
fresh-source metrics gap as a blocker. No changes to catalog selection,
customer state, release authority or default runtime.

Use the local installed catalog driver pin, independent of the child reply.
Read only bounded, strictly decoded UTF-8 JSON. Reject duplicate keys and
nonfinite numbers. A successful staged run after #2436 can prove fresh
metrics on its own build but never clears the installed release requirement.
