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
