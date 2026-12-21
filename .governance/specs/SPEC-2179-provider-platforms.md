# SPEC-2179 · Complete pinned operator provider hosts

Active Development requirement for #2179; supports SPEC-2089 GA-2089-1/2
and SPEC-2171. Dependencies #2177/#2178 consume the resulting host catalog.

- **AC-2179-1:** Core `@cli` exposes the six published CLI hosts and `@tui`
  exposes the five published TUI hosts from their exact current pinned
  `service.json`. Preserve Core metadata, versions, on-demand behavior and
  existing x64 payload pins. Add no inferred host or fallback.
- **AC-2179-2:** Every host entry retains the published asset name, URL,
  archive type, SHA-256, command, args and checksum descriptor. Verify each
  entry against the immutable stable release inventory already pinned in
  `scripts/operator-tool-packaging-lib.mjs`; publisher manifests must themselves
  match the inventory digests before copying their artifact platforms.
- **AC-2179-3:** Test exact provider host sets and catalog pins, selection of
  each supported host, and rejection of unsupported hosts (including TUI Windows
  ARM64). Protected scoped packaging contracts remain unchanged.

Proof: `tests/operator-provider-platforms.test.js` plus existing artifact host
selection tests. Verified publisher manifests come from the retained #2175
candidate operator-tools bundle, independently checked against current pins.
These are source/catalog proofs, not native execution on every supported host
or authority to publish, deploy, or declare GA.
