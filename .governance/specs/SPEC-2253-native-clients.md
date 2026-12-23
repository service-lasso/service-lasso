# Automated consumer and catalog qualification (#2253)

Active extension of SPEC-2202 R5 through R7, #2209 and #2244. Start with
an empty private workspace, catalog declarations from this exact checkout
and explicitly supplied native development companions. Without a JS runtime
on the service path, verify a cold install, configuration, real readiness,
API replacement retaining the live process, restart, stop and verified warm
reuse. Validate release provenance, reject missing or malformed evidence and
retain disposable inputs on a teardown failure. No installation from npm
archives or preconfigured user home. Linux first. Require explicit evidence
for each supported platform before qualification.

Expand to catalog-fetched unchanged CLI, TUI, Admin, embedded exports, SDK,
owner-selected signed channel upgrade and rollback. Verify each supported
journey, never infer compatibility from a descriptor, help output or mock.
One unattended entry point under rust/acceptance/clients.mjs must fail full
qualification until all consumer and host evidence is present. No deployment,
default switch or live workspace migration.
