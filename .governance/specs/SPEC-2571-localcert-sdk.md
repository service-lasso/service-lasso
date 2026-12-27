# Development · #2571 · Actual guarded local certificate SDK proof

## S1 · Scope and dependency
Under SPEC-2570 G3 and #2379, use the unchanged real MCP SDK against the exact
coordinator-owned candidate. Copy shipped @localcert and @java manifests byte-for-byte
into a generated private catalog; Java is a graph declaration, never executed.
Use Configuration install_service through ordinary catalog acquisition and real
confirmation, then fixed run_setup_step generate-key-cert on a fresh stopped service.
No caller commands, altered declarations, trust installation, renewal, arbitrary
setup step, production adoption or new runtime authority.

## S2 · Required observations
Record an actual failing baseline before the correction. Denied role, unknown step,
caller arguments, wrong confirmation and changed request must leave source and data
unchanged. Confirm the dependency chain publishes exactly the complete five-file set.
Validate private keys and certificates through localcert_setup.py verify; never emit
private bytes, tokens or confirmation phrases. After confirmed gateway exit/restart,
repeat the same operation: require durable replay with identical bytes and metadata.

## S3 · Evidence and failure retention
Pin revision, participant executable and shipped manifest SHA256 identities. Bound
readiness, requests and teardown, requiring confirmed child exit. Preserve generated
private roots on failure, interruption or uncertain teardown; remove only owned
successful roots. Separate baseline, source, actual SDK and hosted evidence; no
selection or adoption authority follows from this proof.
