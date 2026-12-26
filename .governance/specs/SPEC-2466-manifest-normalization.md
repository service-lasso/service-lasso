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
