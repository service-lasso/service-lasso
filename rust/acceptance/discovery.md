# Public native discovery baseline

After building the reference and native API/process binaries, run
`node rust/acceptance/discovery.mjs ABSOLUTE_BIN_DIR`. The suite reuses the
HTTP fixture custody helper from #2263 and creates its own private workspace,
identities and catalog. Native PATH is empty. No existing endpoint or provider
is an input.

The receipt checks the runtime capability contract and public catalog, both
security wrappers for anonymous/admin/observer identities, exact admin actor
metadata against the real reference, refusal to infer permissions from public
reads or spoofed ingress headers, unavailable first-run reveal/ack and foreign
origin denial. Unsupported feature flags stay false. Natural close is required
before deleting generated data; a forced or unconfirmed shutdown retains it.

This is #2283, the token-mode baseline under #2269. It explicitly reports
`qualified:false`: trusted-ingress/provider login and Broker-backed positive
first-run provisioning/acknowledgement remain unfinished. The native 503
`first_run_vault_not_ready` means no credential source is available; it cannot
be interpreted as a completed first-run flow. The public blocked anonymous
profile deliberately does not claim parity with the reference's implicit
loopback local-root default. #2248's full qualification gaps remain enforced.
