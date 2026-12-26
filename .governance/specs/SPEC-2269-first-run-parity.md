# Development · #2269 · Paired public first-run compatibility

## F1 · Authenticated product and reference journeys
Under #2248 H1-H3 and #2379 compare the actual loopback reference
listener on an isolated generated pending operator store with the actual
native managed Broker onboarding path. Exercise pending reveal, repeated
reveal, acknowledgement, denial after acknowledgement and after reopen.
Compare safe firstRun fields, status, vault field names, policy markers,
error codes and non-disclosure. Never project passwords, tokens, responses,
private roots or paths in a receipt. No borrowed live credentials.

## F2 · Custody and limits
Use only owned temporary workspaces with bounded requests, no remote
authority or ambient identity. Keep the reference secret separate from
native provisioning. Require successful listener teardown before removal.
Reject malformed or changed projections. Invoke from combined Chromium
acceptance, preserving all independent login, redaction and restart cases.
This is first-run HTTP parity only. External provider login, ingress,
installed Admin, production migration, default changes and GA remain gated.
