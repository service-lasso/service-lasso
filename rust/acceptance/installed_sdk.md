# Packaged HTTP MCP checks on native Linux x64 and ARM64

Use the normal reference build and SDK dependencies in this checkout.
Use trusted development inputs only. The pin file contains a `pair`
(the same `core` and `cli` pins as the installed archive rehearsal)
and `helpers` keyed by `lasso-process-fixture`, `examples/log-emitter`
and `examples/update-http-fixture`. Each helper has an absolute `path`
and independently recorded `sha256` from its test build. Keep that file
private. The CLI archive is verified as part of the pair. This test
only executes the three Core components and generated fixture helpers
on the native side. The external test driver and reference use Node.

Run from the repository root with private pins and receipt paths.

```sh
python3 -B rust/acceptance/installed_sdk.py "$pins" >"$receipt" &&
python3 -B rust/acceptance/installed_sdk_refusals.py "$pins" "$receipt"
```

Use the freshly captured receipt in the same protected run. The second
command checks its contents and exercises refusals. It cannot authenticate
a third-party receipt. The complete inventory and 21 distinct error
observations are required. Some error observations exercise domain errors
rather than permission checks. The existing SDK assertions verify their
specific semantics. The reference context uses the verified Core version
for packaged runs and keeps the ordinary source version otherwise.
These checks cover generated HTTP SDK traffic only. Stdio, upgrades,
other hosts and production migration have independent gates.

## Same-extraction transport checks

With the same private pin format and reference prerequisites, run the
combined checks and keep their receipt distinct from the SDK-only one.

```sh
python3 -B rust/acceptance/installed_transports.py "$pins" >"$combined" &&
python3 -B rust/acceptance/installed_transport_refusals.py "$pins" "$combined"
```

The stdio SDK must actually observe the frozen names. The HTTP comparison
must match all 19 focused cases and keep its eight explicit exclusions.
The opt-in loopback viewer trial uses an ephemeral generated authority.
It cannot establish production issuer deployment or other role support.
All native executable and fixture bytes are rechecked at each boundary.

The Linux transport command also runs discovery, configuration, diagnostics,
current logs, resumed reads, MCP reconnection and three capacity trials on
the same extraction. Each of the six continuity invocations must echo its
own fresh challenge. Offline checks validate structure and uniqueness only.
A receipt alone cannot establish freshness. Broker event pages require a
separate fixture and remain outside this installed profile. These focused
checks preserve all reported compatibility gaps.
