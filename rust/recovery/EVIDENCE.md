# SPEC-2194 R3 local Linux installed-client evidence

Direct proof passed on Linux with the unchanged existing installed Rust TUI.
The replay command is in README.md; input binaries are explicitly selected.
Evidence bundle `lasso-tui2197-proof-3` is retained externally by issue #2197
owner until integration replay and closure. No live workspace files changed.

| Input | SHA256 |
| --- | --- |
| supervisor | `b5783b007907351407855582ffaf53e7869d3dce1dd52d0bd6de1f7a33b72e64` |
| engine | `6fa6fe05385a5ac4d6e5942cea056ff7851320342225bfa7dc08cb2189df0616` |
| tui | `53bc2c13d8c25fe089de7bebfc7151df4a77c449bafe5a2dc0932481cd64b7c2` |

One actual TUI PID `1946903` remained throughout; no keys were sent.
| Stage | Last success (UTC) | API generatedAt | Rows |
| --- | --- | --- | --- |
| initial | 14:11:38 UTC | 2026-12-22T14:11:38.349Z | 2 |
| crash-recovered | 14:11:48 UTC | 2026-12-22T14:11:48.636Z | 2 |
| activated | 14:11:58 UTC | 2026-12-22T14:11:58.917Z | 5 |
| rolled-back | 14:12:14 UTC | 2026-12-22T14:12:14.304Z | 5 |

The three outage captures explicitly show `Stale` and `Core inventory unavailable`.
Independent worker observer completed 868 probes with zero failures,
maximum sampling gap 0.0426s, and samples in every phase.
Crash-to-fresh-client interval was 10.277s including the intentional
6.5-second outage. Generations advanced 1→2 (external death), 3 (activation),
4 (failed candidate), 5 (rollback), 6 (shutdown). Four healthy engine PIDs
were distinct; worker PID, listener and identity stayed constant.

Verified negative controls: cached timestamp, wrong inventory count/identity,
unauthenticated read, POST mutation, stale-generation crash, HTTP503 outage.
Owned engine/worker exited after shutdown; the private tmux server and temporary
snapshots were removed. Event reader completed with no errors. No credentials
were present in terminal/output evidence.

Earlier `proof-1` retained a failed immediate `/proc/exe` assertion caused by
tmux shell-to-exec scheduling; the driver now bounds that wait to three seconds.
`proof-2` passed before the strengthened observer completion/result checks;
`proof-3` repeats the actual scenario after those review changes.

Limits: local Linux PTY evidence only. Native Windows supervisor tests belong
to #2196. Worker continuity is sampled, and API interruption is permitted.
Malformed local snapshot rollback is not package/persistent-upgrade qualification.
These binary hashes bind this run; exact integrated-tree replay remains required.
