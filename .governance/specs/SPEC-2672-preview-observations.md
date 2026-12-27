# #2672 · Read-only diagnostic preview observations

Development; cli110. Parents #2466/#2616/#2667. Reuse the exact #2626 held
RuntimeLogs source at `7b0e34d2` through its normal dependency PR #2628.

## O1 · Existing source authority, private preparation only

Prepare a private Linux test-only source under State, using the same existing
`io` capability walk, owner/regular/single-link policy and expected whole manifest
binding as HealthSource and RuntimeLogs. It must compile only under tests and
have no production export, Runtime/API/launcher wiring, ambient root or new source
environment override. Generated fixtures own their explicit catalog/service roots.
The later exact owner/actor activation is a distinct gate: a stored running flag,
PID, source path or generated marker never grants liveness or execution authority.

## O2 · Facts, not invented defaults

Broker presence/known absence comes from complete held manifest bytes matching
the owner's expected declaration. This is different from a missing API field;
it is not broker-policy validation or a credential/grant. The only command source
is the existing canonical `.state/runtime.json` v1 document. Require its exact
schema and explicit nullable/string `command` member: null or empty string is
unredacted, nonempty string is redacted. Missing document/member, unsupported
schema, malformed JSON or unsettled runtime siblings are unavailable. Never copy
the command, environment value or other raw document content into public output.

Counts come only from the existing held three-current-file RuntimeLogs source,
with complete original service/stdout/stderr files and final byte/identity checks.
An empty present file can prove zero; a missing file, rejected capture or live
ring window cannot. Initial conservative admission requires all three files.
Apply JavaScript nonblank-line semantics, including CRLF/BOM/NEL differences.
Do not infer rotated archive coverage, missing history, compatibility or adoption.

## O3 · Retained custody and bounded read-only behavior

Keep original catalog/service/state/log directory and file identities through
capture and final verification. Reuse no-follow/nonblocking opens; reject aliases,
special files, multiple links, owner/mode failures, pending runtime siblings and
replacement/byte/permission drift. Bound directory entries and all reads before
allocation; keep existing RuntimeLogs per-file/request limits and charge other
source reads to a finite request budget. The private source returns only the two
presence facts and three counts after revalidation; missing/unsafe observations
cannot construct complete metadata. No recovery, migration, file creation,
rewrite, deletion, process inspection, signal, network call or command execution.
No cross-file atomicity or hostile same-UID exclusion is claimed.

## O4 · Generated proof and guarded delivery

Use actual unchanged public reference observations over generated valid manifests,
canonical v1 runtime documents and three current files. Compare presence and
counts, including empty/nonempty commands, broker absence/presence, blank and
Unicode lines. Prove missing/member/schema/pending, aliases/special files, quotas,
original-object/name/content/mode drift and final revalidation refusal, with full
original file metadata/bytes unchanged by the observer. Keep raw values private
and retain failed fixtures. Preserve all existing previous-reader and cross-host
gates; this initial source prototype does not activate them or add public flags.

Sign and immediately push, obtain distinct exact review, run applicable tests and
normal dependency-aware develop delivery, then postmerge/closure. Production
source activation, complete canonical metadata, API/installed routing and owner-held
writer/output/adoption decisions remain separately gated and explicitly open.

## O2 checkpoint · Private generated source
The Linux test-only prototype retains the original directories, manifest, explicit
canonical runtime-state v1 document and all three present current log files. It
rechecks named and held identities, bytes, modes and pending sibling inventory
before returning only presence booleans and complete nonblank line counts. Tests
cover missing observations, pending records, command null/string distinction,
log changes and chmod-only drift. State library tests and strict all-target
Clippy pass locally. Generated public-reference differential proof, broader
negative controls and host qualification remain outstanding; no production
constructor, API, launcher or command routing is enabled by this checkpoint.
