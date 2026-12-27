# Development · #2466 · Canonical manifest normalization primitives

## N1 · Canonical metadata primitives

Prepare reusable Rust normalization/validation primitives against the unchanged
validateServiceManifest reference. First isolate metadata/header parsing: service
identity, required name/description, version, role, enabled/autostart and forbidden
top-level schedules. Match JavaScript trimming (BOM included, NEL retained),
canonical portable identifier syntax/reserved names, optional-field omission and
exact field ordering. Preserve reference behavior where malformed optional
version/enabled/autostart values are omitted instead of inventing a stricter rule.
Metadata parsing is separate from existing native filesystem admission: keep
native case-fold/redirect/owner refusals unchanged and do not grant path authority.

The header result is explicitly partial; it must never be treated as acceptance
of a whole manifest. Do not expose a complete normalized-manifest type until every
supported domain has its actual canonical validation and normalization proof.
Bound decoding/output and fail malformed influenced fields without echoing private
values. No Runtime, discovery, catalog or launcher integration is enabled by N1.

## N2 · Complete validation/normalization map

Map the canonical parser's fields and cross-field rules before each domain:
dependencies and provider references, execution configuration, environment/selectors,
ports/endpoints, health checks, setup/materialization, artifacts/checksums/updates,
actions/schedules/forms, hooks/Doctor/restart, files/logs/stdin/terminal, isolation
and Broker policy/collisions. Unknown fields follow the actual reference policy;
unsupported known domains cannot be silently treated as validated. Reuse existing
catalog registration identity/checksum/authority admission where appropriate,
while keeping read-only normalization separate from release acquisition authority.

Do not weaken native alias/physical-root safeguards to mimic permissive reference
path access. Missing direct-child manifests and malformed known fields must not
be silently skipped in future canonical discovery. Existing Runtime Inventory
behavior remains untouched until a separately reviewed integration and complete
relevant differential proof establish its new contract.

## N3 · Differential and integration gates

Use an isolated issue branch from develop, pin the unchanged TypeScript validator
and locked compiler inputs, and compare actual accepted normalized metadata and
refused inputs through real Rust/Node processes. Exercise whitespace/Unicode,
reserved names and size boundaries, absent/null/wrong types, enums, optional
omission and forbidden schedules. Preserve exact source/native/reference pins,
failed observations and unexecuted host limitations. Pure primitive proof creates
no discovery, Runtime, writer, reader-migration or command admission.

Subsequent domain and discovery integration require specs, meaningful differential
and negative tests, distinct exact review, relevant hosted gates and normal
eligible develop delivery. No additional persistence, compatibility files,
installation output contract, production trust/default, live migration or release
authority is granted. #2465's owner-held persistence/output decision stays separate.

N1 implementation exposes only a partial Header result with private fields and
no whole-manifest constructor or Runtime/discovery callsite. The paired process
driver exercises 146 header vectors plus every actual catalog manifest header,
using the unchanged full TypeScript validator as reference. A separate bounded
input refusal retains the native input limit. Canonical COM0/LPT0 metadata syntax
is tested without changing stricter native filesystem admission; canonical wrong
optional version/enabled/autostart types remain omitted. Generic fixture errors
refuse without echoing input values. Linux/Windows workflow wiring builds the
example before running this same proof; hosted outcomes remain outstanding.

## N2-A · Artifact metadata primitive

Next normalize the canonical artifact domain into a separate metadata-only type:
archive kind, GitHub source metadata, nonempty platform definitions, archive-type
enums, optional command/arguments, asset identity strings, direct SHA256 spelling
and checksum metadata. Match actual trimming, omitted wrong optional source types,
exactly-one checksum value/asset-name normalization, and trimmed object-key
collisions/order as JavaScript Object.fromEntries. Test numeric-looking keys and
last-write behavior explicitly. This performs no network, filesystem or command
operation and cannot construct an Installer Selection or release authority.

The reference metadata validator permits opaque nonempty checksum.value and does
not enforce acquisition's approved repository/tag/URL/checksum trust decisions.
Preserve that parsing distinction; existing catalog registration and acquisition
must still enforce their independent stricter authority/payload checks. Do not
reuse release authority admission as a substitute for canonical parsing or infer
release approval from successful metadata normalization. Generic errors expose no
input values. A partial artifact result still leaves header and all other domains
unvalidated; whole-manifest/Runtime/discovery admission stays disabled.

N2-A exact edfac41cc0fbdfa7f3473d6d929f416cbbc7df70 passed 140 artifact
comparisons (61 accepted, 79 refused, including 17 real catalog manifests),
while all 163 N1 header comparisons remained green. Native qualification
binary SHA256 18c0be78a46405f8427afb4d0e90847e498db069fee0d1284565ec191d36730a
is frozen under `_verification/core2466/primitives-edfac41c`. Strict all-target
Clippy and distinct scoped review passed; acquisition and whole-manifest
admission remain false.

## N2-B · Dependency and command-string primitives

Normalize dependency lists, required/provided string maps, environment/global
maps, execution provider, executable, arguments and commandline maps as pure
metadata. Preserve trimmed dependency/argument strings, untrimmed map values,
JavaScript key normalization/order and last-write behavior. Environment arrays
retain their exact strings; canonical empty arrays are allowed, while nonempty
entries must contain nonblank strings. Require declared top-level execservice in
normalized depend_on, without resolving a provider, checking process state or
interpreting any command, selector or environment value.

This partial type excludes numeric execution configuration, port declarations,
setup-provider cross-references and all remaining domains. Broker collisions and
other cross-domain rules require the later complete validator. Existing provider
execution/export owners remain unchanged; no environment is read, exported or
passed to a child by normalization. Use actual canonical differential and malformed
input controls before any integration.

## N2-C · File and template declaration metadata

Normalize install/config declaration objects independently from materialization.
Missing declarations are omitted; present declarations must be objects. Optional
files/templates must be arrays of objects with required string fields. Trim and
require nonblank file paths and template source/target strings using canonical
JavaScript whitespace; preserve file content exactly, including empty content.
Preserve empty arrays, ignore unknown fields, and reject any own ephemeral field
on an entry regardless of its value. No path is resolved, selected, authorized,
read or written. This partial result cannot authorize install/config actions,
Broker outputs, Runtime discovery, persistence or reader migration.

Compare actual unchanged full TypeScript normalization against the isolated Rust
primitive for absent/null/wrong types, malformed arrays and entries, whitespace,
empty arrays/content, unknown fields and explicit ephemeral false/null. Include
all actual catalog manifests and preserve source/lock/native pins and generic
non-echoing refusal. Existing header/artifact/execution comparisons must remain
green. #2465 persistence/output remains held; declaration acceptance grants no
path or effect authority and does not validate the remaining manifest domains.

N2-C exact 71087c998829f730b8cb0b790507af065e975128 passed 178 paired
comparisons (74 accepted, 104 refused, 17 real manifests), retained all 163 header,
140 artifact and 132 execution comparisons, and passed locked build/strict
all-target Clippy and distinct bounded review. Qualification binary SHA256
241afd666bed26074efd792e5ea2af66247c58f425ddf86a303eb3e1935559c1.

## N2-D · Stdin and terminal declaration metadata

Normalize optional stdin/terminal objects without enabling either transport.
Require enabled booleans, exact direct stdin provider when present, strict
optional terminal readOnly boolean, integer rows/cols in 1..1000, idleTimeoutMs
in 60000..86400000 and maxSessionMs in 3600000..604800000. Match JavaScript
numeric semantics for integral exponent/decimal encodings within these small
bounds and omission of absent members; reject null, wrong types and fractions.
Unknown fields are ignored per the unchanged validator. No terminal allocation,
stdin delivery, process launch, capability projection or runtime admission is
granted. Whole-manifest/cross-domain checks remain outstanding.

Pair actual unchanged TypeScript and bounded native processes for missing/empty,
wrong-type/null, enum whitespace, all bounds and adjacent values, decimal/exponent
integral spelling, booleans, and raw JSON numeric cases. Include real catalog
manifests, retain earlier domain comparisons and wire both hosted native proofs.
No global numeric decoding feature or persisted representation change is allowed.

N2-D exact d393633dd3631f3a2120ad7083065c7fa74b046e passed 152 paired
comparisons (55 accepted, 97 refused), retained all prior domain comparisons,
locked build/strict Clippy and distinct bounded review. No transport admission.

## N2-E · Log-source declaration metadata

Normalize optional logSources arrays with unique case-sensitive trimmed ASCII
letter-leading IDs containing letters/digits/underscore/dot/hyphen, excluding
exact default/stdout/stderr. Require trimmed labels and file/glob types, path for
file and pattern for glob. Normalize backslashes to slashes and reject absolute
slash/ASCII drive prefixes and exact parent segments in either path field.
Preserve the reference's purely lexical treatment of dots, repeated separators,
glob syntax, Unicode and other strings; no filesystem containment claim follows.
Optional format must be exact text/json/ndjson. Ignore unknown fields.

Pair unchanged full validator output/refusal through actual processes for every
shape, reserved/duplicate ID and case distinction, Unicode trim, required and
extra path fields, drive/UNC/parent traversal, enum whitespace and real catalog
manifests. Keep native physical-root/alias admission untouched. No files are
opened, logs tailed, routes enabled or runtime capability granted. Retain prior
primitive proofs and native host workflow wiring.

N2-E exact db70060a7abd9f0fa50e6b0db2e72e4f943c68f2 passed 259 paired
comparisons (110 accepted, 149 refused), retained all prior primitive proofs and
locked build/strict Clippy, and received distinct bounded review.

## N2-F · Files-root declaration metadata

Normalize optional files objects: optional strict enabled boolean and optional
roots array. Require unique case-sensitive IDs matching ASCII letter then
letters/digits/underscore/colon/hyphen, nonblank trimmed labels and paths, default
read-only or exact read-only/read-write mode and optional strict hidden/protected
booleans. Ignore unknown fields as the reference does. Match host-specific
Node path.isAbsolute (POSIX versus Windows) and parent-segment refusal over both
slash forms while preserving the original trimmed path spelling.

This is lexical metadata parsing only, with no file root opening, symlink
resolution, authorization, mutation or capability advertisement. Stricter native
physical path admission remains unchanged. Pair both host workflows against the
actual host Node reference, including drive-relative/absolute, slash/backslash
rooted paths, exact versus similar parent segments, enums and boolean types,
duplicate/trimmed/case-distinct IDs and real catalog manifests. Retain earlier
primitive proofs and keep whole-manifest admission false.

N2-F exact 04527b9817ca7cbbb127ee4691f5c81607edaeb9 passed 236 Linux paired
comparisons (83 accepted, 153 refused), all previous proofs, strict Clippy and
distinct bounded review. Actual Windows host semantics remain unqualified.

## N2-G/H · Ingress and endpoint metadata packet

Normalize optional ingress singleton-or-array declarations, optional nonblank
trimmed unique case-sensitive domain, required proxy type http/fastcgi, optional
nonblank endpoint/root and required root for fastcgi. Ignore unknown fields.
Do not parse URLs/domains, connect, resolve endpoint selectors or serve proxies.

Separately normalize optional endpoint arrays with unique ASCII selector IDs,
required exact kind network/url/mount/device, canonical optional enums and
booleans. Optional label/bind wrong types are omitted and strings trimmed.
Nonblank optional target/url remain strings; URL endpoints require one and
network endpoints require port object. Reject any env/globalenv/export/exports
field even null. Port default 0..65535, optional strategy/policy enum and ordered
nonempty range 1..65535 follow the canonical parser's bounded integer semantics.
No port binding, network lookup, generated export, route or capability is granted.

Use independent actual unchanged TypeScript differential processes for both
domains with malformed shapes, trimmed collisions, case distinction, exact enums,
optional omission, cross-field requirements, range bounds/order, null/wrong
types and raw decimal/exponent numeric controls plus all real catalog manifests.
Retain all prior primitive proofs and generic non-echoing refusal. Review this
related packet together while preserving signed immediate pushes per commit.

## N2-N · Manifest-only raw number decoding correction

A targeted 252-case boundary probe found four input decimals rounded to integers
by the previous generic JSON decoder before primitive validation. For example
terminal.rows 0.9999999999999999 incorrectly became 1. Replace the qualification
input path with an explicitly manifest-only bounded raw decoder that interprets
number lexemes using Rust's correctly rounded f64 parser before domain checks.
Preserve existing byte/depth/array/object/string quotas and duplicate-key refusal.
Keep malformed/non-finite numeric refusal explicit. All values have JavaScript
Number interpretation in this dedicated path, including integer lexemes.

Enable only serde_json raw_value support to retain lexemes, not float_roundtrip
or arbitrary_precision. Raw-value support must not alter ordinary persisted
serde decoding; prove the existing state decoder retains its behavior while the
new manifest path correctly refuses the established decimals. No state reader,
writer, Runtime parser or global numerical representation is changed. Require
actual raw paired regressions for terminal/port boundaries and all prior domains.
Unbounded-number output canonicalization remains separate and unadmitted.

N2-N exact 6dc6eb8b4d4054f8d2b5a526c9ce6ef134ce7002 received distinct
bounded review. Interactive404 and endpoint187 include established raw rounding
regressions; all prior comparisons and strict Clippy passed. The next quota
correction enforces array capacity during collection rather than after allocation.

## N2-I · Monitoring, restart and execution-order policy metadata

Normalize optional monitoring/restartPolicy/execconfig objects without starting
monitoring, restarting a process or altering service order. Optional booleans are
strict. Monitoring intervalSeconds/unhealthyThreshold minimum1, startupGraceSeconds
minimum0; restart maxAttempts/backoffSeconds minimum0; execconfig serviceorder
minimum0 follow JavaScript finite whole-number semantics, including large values
beyond u64. Preserve absent fields and ignore unknown ones per the reference.

Use the dedicated manifest raw decoder and an isolated serialized-number type
with established ryu-js formatting to match JSON.stringify spelling (including
large decimal/exponent thresholds and negative zero). No global numeric feature,
persisted journal decoder or Runtime policy representation changes. The private
number representation cannot authorize scheduling or execution. Pair actual
unchanged TypeScript with large integers, exponent/decimal lexemes, rounding
boundaries, booleans, null/types, minima and every real catalog manifest. Keep
all earlier primitive proofs and state-decoder contrast test green.

## N2-J · Hook and Doctor declaration metadata

Normalize optional Doctor and lifecycle hooks objects without executing commands
or authorizing repairs/restarts. Doctor strict optional enabled, whole timeout
minimum1, exact block/warn/continue failure policy and optional steps reuse the
scoped canonical number and environment-map primitives. Each step requires
nonblank trimmed name/command; optional string-array args are trimmed including
empty strings, cwd wrong types are omitted and string cwd trimmed even empty,
timeout minimum1, exact failure policy and canonical env map. Unknown step/Doctor
fields are ignored. Lifecycle hooks reject unknown phases and admit only
preRestart/postRestart/preUpgrade/postUpgrade/rollback/onFailure arrays.

Pair unchanged full TypeScript with wrong/null shapes, optional omission,
Unicode trimming, empty args/cwd, wrong argument types, large/raw numeric
timeouts, enum whitespace, unknown phases and every real catalog manifest.
Reuse private helpers without exporting execution or ambient environment access.
Retain all earlier proofs and state-decoder contrast. Successful metadata remains
partial and cannot authorize commands, Doctor mutations or Runtime discovery.

## N2-K · Isolation declaration metadata

Normalize optional isolation object with exact direct/compose-scripts mode and
none/limits/dedicated-user/hardened requirement, optional nonblank string workspace
array with host lexical relative-path checks, and optional limits object. Reject
unknown isolation/limit fields. CPU is whole1..100; memoryMb and pids are whole
minimum1 with JavaScript large-number interpretation/serialization. Preserve
absent and empty arrays/objects as canonical.

This metadata cannot evaluate, promise or establish OS isolation, capabilities,
limits, user identity, execution or filesystem access. Pair unchanged validator
with every enum, unknown/case/whitespace fields, array/path bounds, wrong/null
shapes, boolean/fraction/large/raw numeric limits and real catalog manifests.
Reuse existing private lexical path/numeric helpers without changing their
behavior, keep host differences and native physical admission separate, retain
all earlier domain proofs and strict state-decoder contrast.

## N2-L · Healthcheck declaration metadata

Normalize singular healthcheck or nonempty plural healthchecks, refusing both
present. Plural entries need unique case-sensitive nonblank trimmed IDs and
default required true. Select representative healthcheck by actual role/order:
provider selects first required non-process; service selects first required or
first entry. Validate influencing role exactly, preserve optional singular IDs
and required flags, and normalize readiness whole numbers with canonical minima.

Support process/http/tcp/udp/file/variable declaration shapes. Preserve lexical
strings and selectors without probing, resolving or authorizing them. HTTP
expected_status preserves any finite numeric value (wrong types omitted) and
cookies use canonical string maps. TCP permits the reference's empty form,
rejects deprecated aliases and mixed address versus host/port. UDP requires
address or paired host/port plus nonblank send/expect. Numeric ports are integers
1..65535; string selectors remain opaque nonblank text. Match omitted/unknown
fields and use manifest-only raw numeric decoding/serialization. Existing
non-finite-input quota/refusal remains explicit and whole-manifest admission false.

Pair actual unchanged full TypeScript for shape, enum spelling, defaults, role
selection/order, IDs, selectors, aliases, boundaries and raw decimal/fractional
HTTP status, readiness values and all catalog manifests. No health execution,
network/file access, readiness projection or Runtime grammar adoption follows.
Retain previous domain proofs and persisted decoder contrast.

## N3-R · Explicit native input refusal envelope

Document and exercise deliberate input limits separately from canonical domain
comparisons. Preserve strict duplicate-key refusal, finite-only number decoding,
Unicode scalar strings, and existing byte/depth/object/array/string quotas.
Actual JavaScript may accept inputs outside that envelope, including duplicate
keys with last-write semantics, unpaired surrogate strings and ignored fields
containing overflowing numbers or excessive nesting/size. Report these as
reference-accepted native refusals, never exact whole-manifest parity.

Use real unchanged validator and native processes to prove those disagreements
and unchanged generic non-echoing refusal. This test must not weaken decoding,
change limits, reconstruct malformed text or grant any discovery/path/effect
authority. Keep finite bounded domain comparisons independent and all remaining
known unvalidated domains explicit before future admission/integration.


## N2-M · Port, URL and ordering metadata

Normalize optional ports as trimmed-key integer maps in 0..65535; preserve
canonical JavaScript property ordering and trimmed-key collision semantics.
Port mappings admit string or finite number values and convert numbers with
JavaScript number spelling. URL entries require string label and URL, preserve
empty trimmed strings, and include trimmed kind only when its input is a string.
These declarations grant no socket, URL, filesystem or service admission.

Validate top-level serviceorder as a whole number with minimum zero and prefer
it over nested execconfig.serviceorder, while still validating the nested input.
Retain omission and explicit-invalid distinctions. Pair actual unchanged canonical
TypeScript with raw number boundaries, keys, empty strings, malformed shapes,
precedence and all applicable catalog manifests. Keep whole-manifest admission
and discovery disabled; this packet extends only private partial metadata.


## N2-N · Update policy declarations

Normalize update policy metadata only after existing artifact metadata validation.
Match boolean enabled, exact mode and running-service enums, nonblank trimmed
track and whole check interval >=60. Preserve disabled/active/install cross-field
requirements and artifact presence. Install windows require canonical HH:mm
start/end, optional exact weekday arrays and string-only trimmed timezone.
No timezone resolution, scheduling, update download/install or trust selection.

Pair unchanged full validator for malformed shapes, enums, cross-field matrix,
raw number boundaries, window strings and all catalog manifests. Preserve earlier
partial proofs and explicit native input envelope; whole-manifest admission,
Runtime/discovery and writer effects remain disabled.


## N2-O · Setup step declarations

Normalize optional setup/steps objects with canonical trimmed step keys and
JavaScript ordering/collision behavior. Preserve string-only optional text,
required nonblank execution-provider/cwd fields, trimmed args/dependencies, exact
command/environment maps, whole timeout >=1 and closed rerun policies.
Creates/outputs/fingerprint arrays require 1..32 entries; creates/outputs use the
existing host lexical service-relative guard, fingerprint entries are nonblank
trimmed templates and ifChanged requires fingerprint. No filesystem access,
provider resolution, setup execution or generated writer authority.

Pair actual unchanged TypeScript for shapes, omissions, empty strings, maps,
rerun dependencies, raw numeric boundaries, host lexical paths, array limits and
all catalog inputs. Preserve all prior domain and persisted-decoder controls.

N2-O dependency admission additionally requires each final normalized step execution
provider in normalized service depend_on or that step depend_on; this is lexical
reference checking only, not provider resolution or Runtime admission.


## N2-P · Broker policy declarations

Normalize Broker declaration metadata only: files/templates through the existing
materialization primitive; enabled/namespace; buckets, imports, exports, access
grants and writeback/generated-secret declarations. Preserve canonical namespace
and dotted-ref spelling, closed enums, optional versus required text/booleans,
duplicate checks and exact service identity. Validate grant/import/writeback
relationships and env/globalenv alias collisions using normalized declarations.
This is lexical metadata validation, not Broker grant issuance, credential read,
secret generation, provider execution, enrollment or materialization.

Pair the actual unchanged TypeScript validator across malformed shapes, enums,
normalization, duplicates, cross-declaration permissions, optional refs, exact
alias templates, all real catalog manifests and existing refusal-envelope limits.
Keep whole-manifest/discovery admission disabled. No public authority or Runtime
contract follows from this partial Serialize-only result.


## N2-Q · Action, payload and schedule declarations

Normalize action metadata only: exact mode/state/confirmation and manual flags,
trimmed text/args and command/environment maps, whole timeout, required command
backing, lexical workflow step references, recursive restricted payload schema,
inline/reference flags and declared record fields. Attached schedules prohibit
action references, require trimmed nonblank IDs and five/six populated cron
fields, preserve enum policies and opaque bounded JSON parameter objects.

Match JavaScript property ordering/collisions and finite JSON number spelling
inside retained parameter objects using an isolated metadata serializer; never
change persisted state decoding or global serialization features. Cron validation
is declaration syntax only, not calendar evaluation. Payload schemas do not grant
execution or authorize requests. No permissions, action scheduling, file access,
Runtime dispatch, workflow execution or whole-manifest admission follows.

Pair actual unchanged TypeScript for malformed shapes, recursive schema bounds,
commands, enums, schedules, raw-number parameters, all real catalog manifests and
retained native refusal-envelope controls. Keep each known remaining domain and
whole-manifest/discovery authority unqualified until separate complete proof.


## N2-R · Bounded output-capture syntax declarations

Validate outputvarregex as a string map with trimmed nonblank unique names,
JavaScript integer-key ordering and exact retained pattern bytes. Use pinned
regress0.12.0 only as a syntax constructor, default no-u/no-v flags, UTF-16 pattern
units and disabled optimization; never execute matches or replace the existing
Runtime capture engine. Before construction enforce 4096-byte pattern,128-group,
64 nesting-depth and128-alternative limits, at most32 declarations/32768 pattern
bytes total, and a closed Node22 group-prefix check. Reject duplicate normalized
named captures including Unicode escape aliases, and syntax extensions accepted
by the library but rejected by the pinned Node22 reference.

Retain refusal on ambiguous syntax. In particular the observed valid literal
astral named-identifier case remains an explicit native refusal, separately from
canonical comparisons and quota controls. Whole-manifest parity/admission stays
unqualified. No global serde feature, persisted decoder, runtime regex behavior,
credential capture, provider export or execution authority changes.

Actual Node22 new RegExp and full-validator differential controls must cover
legacy escapes, classes, backrefs, assertions, named groups/Unicode aliases,
closed prefix refusals, bounded generated grammar and all real catalog inputs.
Bind exact dependency lock and bytes, preserve research disagreements and prove
existing state decoder behavior. Any further discrepancy remains explicit.


## N3-Q · Composed qualification projection only

Compose all reviewed domain results inside the standalone qualification example,
then compare the complete normalized object with unchanged TypeScript. Reparse
serialized partial results only through the isolated manifest decoder and render
finite numeric/property spelling as JavaScript. Preserve canonical full field
ordering, omission and overlapping-field consistency; fail atomically on any
domain or cross-domain refusal. Unknown fields remain ignored as reference.

Exercise all real catalog manifests, valid combined domains, cross-domain
provider/Broker/health/update relationships, malformed inputs and raw numeric
parameters. Retain the input and capture-syntax refusal envelopes separately.
This example-only composition creates no public whole-manifest constructor,
Runtime/Inventory/discovery callsite, supported command, persistence boundary or
authority. Full admission remains closed until refusal differences are resolved
or a bounded contract is explicitly approved and separately integrated.


## N2-R-U · Unicode capture identifiers

Resolve the observed literal astral identifier refusal without changing pattern
body semantics or finite safety limits. Feed named capture identifiers and named
references (only when a real named capture exists) to the syntax parser as
Unicode code points; retain UTF-16 units everywhere else. Preserve escape/name
uniqueness prechecks, original returned pattern text and no-u/no-v/no-opt flags.
Ambiguous conversion must refuse; never execute a pattern.

Pair raw and Unicode-escaped identifiers/references, references before captures,
duplicate aliases, fake markers in classes/escapes and astral class-range
refusal. The prior valid astral-name difference becomes a normal comparison;
remaining fourteen composed input/resource refusals stay explicit. Complete
Runtime/discovery admission remains closed.

## N3-D · Generated read-only catalog qualification

Build a separate Linux qualification example around the reviewed complete-object
metadata composition. Accept only an explicit absolute generated catalog with a
fixed qualification marker. Read direct directories, excluding only the canonical
removed-service custody directory; missing or invalid service.json must refuse,
and normalized manifest.id must equal the direct directory name. Preserve native
portable-name/case-alias refusals explicitly. Never call Runtime or Inventory,
select artifacts, acquire tools, write state, or execute manifest declarations.

Return only normalized metadata and relative manifest/service paths plus canonical
catalog provenance: source type/repository/tag, locale-sorted unique asset names,
checksum presence and declared packaged version. Use the existing locale comparator
and isolated manifest number/key rendering. Retain all earlier safety refusals;
this example is not production discovery or whole-manifest admission.

Bound catalog count, total input/output bytes and regular manifest files before
collection. Hold no-follow, nonblocking descriptors; reject aliases, nonregular
members and path/identity or size changes during reading. Require unchanged
filesystem bytes and metadata in the actual differential fixture. Compare the
unchanged TS discovery function over the same marked generated roots, including
all shipped manifests, ordering/provenance, missing/invalid manifests, mismatched
IDs, removed custody, aliases, FIFOs, case collisions and aggregate quotas. Record
native-only safety refusals separately from genuine reference disagreement.
Windows filesystem behavior and actual CLI/default discovery remain unqualified.
