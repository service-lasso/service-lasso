# Disposable owner handover proof

SPEC-2202 R7. The controller creates an isolated temporary fixture and accepts
only a path to trusted development binaries. It never accepts a live workspace.
Use a Linux checkout with the reference build and native companions available.

```sh
npm ci
npm run build
node rust/adoption/qualify.mjs /absolute/path/to/native/binaries
```

The script runs the real TypeScript server, stops it, takes the existing
lifecycle lock, copies and hashes the original workspace and checks the
service definitions. It installs the gateway, API worker, custodian and a
disposable service in a separate directory. The native processes receive a
search path containing only these binaries. They share read-only manifest
inputs with the old owner and use separate native state. The controller
checks exclusion of a second owner, service identity across 100 HTTP reads,
clean stop, preservation of the original and backup, and return to the
original TypeScript owner. Output records host, binary hashes and timings.

This controlled exercise uses the TypeScript lock holder throughout the
native trial. It does not qualify unattended live handover, import running
processes, translate accepted native writes back into legacy state, prove
all client journeys, or replace the long-running qualification. The runtime
must refuse automatic rollback if accepted state cannot be represented by
the previous owner. Reverting to stale backup bytes would lose later writes.

## A single portable service record on Linux

With a built TypeScript reference, rustc and the three integrated native
binaries, run the following from a development checkout.

    node rust/adoption/portable.mjs /absolute/path/to/native/binaries

The driver generates an isolated counter service and registry paths. It runs
the real install, configure, start and stop routes under TypeScript. Under
the reference lifecycle lock it backs up the one supported data record,
asks the native owner to configure the stopped service and closes it.
It stages a copy in the resulting empty data directory and starts the
service under Rust with an empty PATH. After clean shutdown the driver checks the unchanged original and
publishes the newer counter through a synced temporary file and rename.
TypeScript then starts the service again. Values must progress from one
to two to three while the backup stays at one.

Only this disposable schema is supported. There are no caller-supplied data
paths. The driver tests a redirected member, an unknown version, an extra
record and a divergent original. It assumes a trusted same-user host and
exclusive access to the generated roots. A failed run preserves its root.
This is evidence about service-owned data, not a converter for databases,
credential stores, operator ledgers or arbitrary existing workspaces.
