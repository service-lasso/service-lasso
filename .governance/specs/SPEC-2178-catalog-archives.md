# SPEC-2178: Catalog-backed ordinary Core archives

Status: Active. Issue: #2178. Parent: #2175. Related: #2177, SPEC-2089.

The owner requires ordinary Core to acquire CLI/TUI artifacts from the pinned
service catalog using its established provider installation and verification.

- AC-2178-1: Both bounded and bundled ordinary GitHub archive staging ship
  `services/@cli/service.json` and `services/@tui/service.json`, preserve pinned
  source/tag/platform/checksum identities, and contain no `operator-tools`
  payload or pre-acquired client `.state`. Existing asset names, SBOMs and
  runtime provenance remain intact.
- AC-2178-2: Clean extracted ordinary archive verification discovers and installs
  the actual pinned clients through that archive's Core provider implementation,
  verifies archive bytes, proves repeat-install reuse and executes native version
  checks. Linux PTY and Windows ConPTY retain their connected, unavailable,
  navigation, Rust and clean-exit behavior against provider-installed TUI bytes.
- AC-2178-3: Protected scoped v3 and retained historical verification contracts,
  independent CLI/TUI releases and release/promotion authority remain unchanged.

Proof: metadata and archive inventory assertions, direct provider clean-install
and reuse, native version and applicable terminal qualification. A source test
is not Windows native evidence. Platform metadata must preserve existing support;
macOS is deferred under current GA policy, not a pass.

## Development verification

- Build passed on Linux Node 24.21.0.
- Bounded and bundled outer archive staging, metadata-only inventories, invalid
  catalog/payload refusal, actual native CLI/TUI versions and archive reuse passed.
- Release ZIP and stable retained inventory regressions passed (31/31 combined).
- Restricted metadata fixture stagers passed (12/12), with ordinary archive
  staging making no client metadata/asset requests; npm historical fixture
  behavior remains separate pending #2177.
- Terminal helper/pair contracts passed 42, with one Windows-native skip.
- Actual Linux PTY passed connected/unavailable, help navigation, Go/Rust modes
  and clean q exit using the provider-installed pinned TUI. Windows ConPTY is
  source-wired and remains a hosted Windows proof obligation.
- Bundled archive test deliberately excludes unrelated baseline downloads; this
  proves the client distribution boundary, not all baseline service acquisition.

Distinct review correction: non-catalog platform verification always requires
retained operator bytes, independent of archive-provided declarations. Both
ordinary client metadata files must equal the trusted source bytes, including
complete host platform membership. Omitted retained receipt and deleted-host
regressions passed; review-fix archive selection passed 4/4 and the combined
credential/archive/ZIP selection passed 18/18.
