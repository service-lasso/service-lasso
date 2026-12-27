# Development · #2544 · Native isolation policy

## I1 · Admission
Under #2268, validate explicit mode, require, workspace and limits, rejecting
malformed policy before effects. Match evaluateServiceIsolation for direct
and compose-scripts. Neither mode confers security. Refuse required limits,
dedicated users and hardening before dispatch. Preserve all other guards.

## I2 · Projection and proofs
Project only validated status to the dashboard. Never claim caps are applied.
Compare against the reference evaluator and prove optional admission and
required refusal with supervised fixtures. No live changes or GA authorization.
