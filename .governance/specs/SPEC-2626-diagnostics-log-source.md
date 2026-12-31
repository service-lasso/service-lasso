# Development · #2626 · Previous runtime logs

## L1 · Fixed current files
For #2272 and #2379, only the supervisor may read the selected service's
logs/runtime/{service,stdout,stderr}.log in a generated or explicitly
selected catalog. Require the current parsed service manifest, safe single
component ID, held owner-controlled non-link directories and single-linked
regular files. Never traverse caller-provided paths. Limit each file to
1 MiB, reject malformed UTF-8, aliases, oversized input and changed
identities or bytes. Capture missing streams as absent and reject a change
in presence. Require at least one real file. No writes, host discovery,
rotation or archive loading. Revalidate at response time.

## L2 · Diagnostic projection
When a service is stopped, identify any verified previous runtime excerpts
separately from live native output. Never fill a failed live read from disk.
Apply existing bounded whole-input redaction, retain the last 40 nonblank
lines per stream, omit source paths, preserve response limits and the
existing Inbox outcome. Limit simultaneous held sources and total bytes.
Missing or rejected evidence leaves the native projection unavailable.
No policy-worker filesystem access or change to observer authority.

## L3 · Generated observations
Exercise alias, replacement, changed content and presence, size and identity
refusals. Compare actual previous and native HTTP responses for selected
and baseline streams, count and clipping, verify secret suppression,
observer denial and unavailable inputs. Preserve failed fixtures and keep
host, archive, migration and publication qualification separate.
