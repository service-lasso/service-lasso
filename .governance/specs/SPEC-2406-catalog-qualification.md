# Isolated archive verification metadata access

Active Development under #2379 / #2383 / SPEC-2177.

1. Both release-artifact tests build their own trusted checkout snapshots.
   Consume the dedicated read-only metadata credential once before any test
   launches children. Reuse this local only as an explicit verification option
   for those generated artifacts. No ambient credential reacquisition, change
   to public default verification, or handoff to user-supplied archives.
2. Supply this value only to the initial provider installer through its existing
   metadata option. The transport permits GitHub metadata only, denies redirects
   and omits the value from asset requests. Never store it on disk, in test
   output, launcher environment or receipt. Preserve real install, reuse,
   exact release and native execution checks.
3. Prove bounded and bundled invocation with a synthetic credential using an
   isolated fetch observer and the actual staged installer. Prove both original
   tests without credentials and preserve hosted checks.
