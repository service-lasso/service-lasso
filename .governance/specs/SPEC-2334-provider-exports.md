# Verified runtime aliases (#2334)

Active under #2267, #2252 and SPEC-2202 R2/R5.

1. Allow the catalog runtime providers @node, @java and @python to declare
   their existing command and root aliases. Resolve against the current
   host's installed, reverified receipt only, never a caller-supplied path.
   Accept only the exact alias/selector pairs declared by those providers.
2. Materialize aliases only for an explicit execservice consumer after
   provider readiness and receipt validation. Keep its own SERVICE_ROOT and
   identity. Preserve explicit consumer variables and forbid ambient search
   path inheritance. Reject undeclared, wrong-provider, unsupported and
   ambiguous substitutions, or stale installations, before process launch.
3. Compare against the reference resolver for all checked-in runtime exports.
   Prove a generated real child observes correct paths with no ambient PATH,
   warm reuse, no provider daemon, drift refusal and confirmed shutdown.
   This is a capability test, not permission to share arbitrary exports,
   adopt production state, repin providers or publish binaries.
