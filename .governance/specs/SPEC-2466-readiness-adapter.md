# #2466 canonical readiness gate adapter

Development. Owner cli110. Parent #2383 / #2379. Independent of the owner-held
#2465 writer/output boundary and #2623 live host-reader decision.

## RG1 - Supplied observation projection

Match src/runtime/cli/readiness.ts from bounded explicit generated observations:
resolved services/workspace roots, source presence/discovery result, ordered
normalized service identity/enabled/role/dependency facts, explicit observed Git
commands and clock. Preserve required-provider and present-provider distinctions,
disabled warnings, blockers and warning ordering, baseline versus overall status,
nextAction precedence, and private observation/output limits. Missing real source
or Git observations are unavailable, not fabricated absent/clean/ready facts.
This initial dormant qualification executable is Linux-only; other hosts refuse.
Only finite validated ID/collation and timestamp/path subsets may be admitted;
record valid-reference safety differences explicitly. Bound services to 4096,
dependencies per service to 256 and total dependency observations to 65536; stop
before retaining more than 4096 unique required providers. Bound the complete
rendered report including newline to 1 MiB before output. No filesystem/process/Git
capture, service effects, Config/Runtime writes, install, production selection,
readiness authority or default transition in this primitive.

## RG2 - Canonical argv, rendering and exit

Implement an isolated adapter for exact `readiness gate` invocation grammar,
--services-root, --workspace-root and --json semantics, duplicates, separate
option-looking values and malformed options against unchanged src/cli.ts.
Resolve only from supplied bounded option/environment/packaged-default/cwd
observations, keeping absent versus blank override precedence exact; absent real
resolution remains unavailable. Preserve JSON/text field and line order and
success versus blocked process exit mapping. Serialize the entire bounded result
before stdout. Static unavailable and invalid-option errors must not echo paths, inputs or secrets.
Invalid options retain canonical exit 1 with deliberate static error text; absent
observations, native quotas or output failure refuse with exit 2. Handle invalid
UTF-8 argv without panic or echo and never retry failed output.
Do not add launcher flags/help or claim an installed dispatcher from this stage.

## RG3 - Independent generated proof and delivery

Invoke the unchanged canonical CLI on disposable generated catalogs and Git
fixtures; compare actual argv, JSON/text output and exit status with native
qualification executable. Bind every native supplied observation to independently
captured generated fixture facts; do not pass an expected ready/status/report as
an assertion. Bound timestamp comparisons without inventing clocks. Cover ready,
empty/missing/disabled/provider/malformed/dirty/no-repository cases and unknown or
unavailable source controls. Verify generated source bytes and metadata before
after and retain failed roots. Native operation runs with Node/Go/Git absent from
PATH; no caller command execution or runtime observation authority is introduced.
Pin source, compiled reference, native binary and frame inventory. Review the
complete final packet before opening a PR, then use required checks and normal
develop delivery. Keep the overall #2466 contract open until installed adapters,
actual source capability and relevant host qualification exist.
