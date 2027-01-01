# Development · #2597 · Read-only health history

## S1 · Fixed member
Under #2272 use existing owned-directory and file checks to read only a
declared service's .state/health.json beneath an absolute physical catalog.
Hold root, service, manifest, state directory and file. Bind the manifest
to the selected service and expected manifest value. Refuse redirection,
unsafe permissions, multiple links, oversized content, replacement and
in-place drift. Check the named chain and held bytes again at consumption.
Return no observation when the history is absent. Never create state or
acquire a writer lease. No authority to select arbitrary private paths.

## S2 · Proof and integration
Exercise temporary real directories, marker-free absence, wrong identity,
redirection, size and mutation. Independently review this reader before
combining it with #2596 in the protected #2540 diagnostic bundle. Missing
or unreliable histories keep an explicit unavailable marker. No automatic
adoption, native history writer or migration credit.
