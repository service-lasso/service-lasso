# SPEC-2278 — Bounded native action execution

Status: active Development; issue #2278; parents #2202 / #2207; follows #2251.

## Intent and reference

Migrate manifest-owned command action execution to the native supervisor without
creating a client-selected executable interface. Reference contracts are
`src/runtime/actions/runs.ts` and `src/contracts/service.ts`. Params and payload
are distinct. The reference selects platform commandline before its mode check;
otherwise it rejects explicit non-command modes. Do not invent handler IDs.

## Requirements

- EXEC-1: An authenticated confirmed request selects only service/action IDs from
  the current registry. Bind the declaration, actor, workspace and executable
  receipt to admission; revalidate policy and declaration before dispatch.
  Existing Broker decisions and Core workspace custody remain authoritative.
- EXEC-2: First native slice accepts an explicitly pinned installed service
  executable with action-scoped `nativeSubcommandsSha256` and bounded literal
  native subcommands, using the setup runner's
  existing program/input custody rules. Manifest args/env/cwd/timeout are bounded
  validated data; no client command, inherited PATH execution or interpreter.
  Retain explicit unsupported evidence for commandline/platform/provider and
  interpreter inputs not yet bound. Supported reference commandline modes remain
  tracked in #2278 until implemented and qualified, rather than silently omitted.
- PAY-1: Keep params independent from payload. Enforce payload required, inline,
  references, allowMixed and schema before any effect. Merge approved reference
  then inline. References use owned service-local bounded regular JSON objects;
  reject traversal, links, directories, oversized or malformed values.
- PAY-2: Match SERVICE_LASSO_ACTION_* and run metadata environment semantics for
  accepted inputs. Only record declared inline metadata fields. No raw payload,
  command/env material or Broker secrets in public projections or ordinary logs.
  Authorization must cover materialization, not merely HTTP admission.
- EXEC-3: Real child work is bounded, cancelled with descendants, and classified
  by definite exit/timeout/cancellation. Reopen cannot repeat an uncertain effect.
  Preserve persisted identity and owned cleanup; no ambiguous automatic retries.
- PROOF-1: Generated executable fixtures prove actual authenticated command
  effects, distinct params/payload, mixed override, allowlisted metadata, payload
  references, confirmation/state/Broker denial, malformed/unsupported inputs,
  timeout/cancellation, restart and duplicate prevention. Run Linux and Windows
  via an automated controller with absolute binary directory and nonzero failure.

## Sequencing and exclusions

New executor/payload modules and tests may proceed independently. Shared Runtime,
workflow executor and API wiring follows actual #2251 integration and distinct
review. #2280 owns response DTOs and terminal command HTTP contract. Handler,
Dagu, shell, arbitrary executables and live adoption have no implicit support.
Source proof does not qualify a release, deployment or production migration.
