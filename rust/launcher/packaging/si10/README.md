# SI-10 hosted connected-client fixture (incomplete draft)

Do not run or add a workflow trigger until the complete fixture and exact
workflow have received distinct review. The files here are preparation only.

`pins.json` is the independently collected archive-identity inventory for
#2772's candidate and public clients. `artifacts.py` verifies archive identity
in memory; its success does not establish which image a process executes.
`cache.py` checks the generated fresh cache and selected Rust TUI command under
an exclusive private-root premise. `terminal.py` observes a real PTY and a
held/revalidated Rust child; failure cleanup does not claim a whole-tree exit.
`context.py` compares process UID, network and mount namespaces, and root.
`network.py` prepares a loopback-only second-owner namespace, drops process
capabilities and sets no-new-privileges. Availability on hosted runners remains
unknown. `test_*.py` contains pure controls that passed in a separate private scratch run; neither those controls nor
these helpers constitute a connected-client trial.

Still required: exact review and native proof of source-pinned full fixture, authenticated ordinary acquisition,
owned process-tree custody, persistent workspace and service data comparison,
post-restart network-absent reuse, closed receipts, failure retention, controlled
terminal replacement/exit negatives, source/asset/executed-image binding, and
an independently reviewed issue-scoped hosted workflow. All previous failures
and #2772's draft status remain unchanged.
