# Focused protected setup readiness

After the reviewed provider/HTTP prerequisites are integrated, build the native
binaries and reference (`npm ci && npm run build`), then run:

```
node rust/acceptance/setup.mjs ABSOLUTE_BIN_DIR
```

The Linux baseline acquires its own exact checksum-pinned public Broker, creates
all private roots/credentials automatically, uses the genuine protected reference
writer and Broker key initialization, and proves native private-probe enrollment,
fresh read-only status, refusal of unsupported bootstrap/effects, locked/unavailable
initialization and restart. Missing/wrong probe credentials cannot commit native
authority. Both listeners and producers are owned and bounded; any unconfirmed
or failed run retains its generated root. No host operator state is consumed.

The protected-source drift check stops the owned Broker before temporarily
moving its store to `owned-held-store.json` under that run's private fixture
directory. If failure interrupts restoration, that file and the native root
remain under the printed `retained owned setup fixture` directory; the expected
Broker store path may be absent. The run fails and grants no fresh authority.
The controller attempts bounded shutdown of its owned gateway and Broker and
retains the directory on any failure or unconfirmed shutdown. Keep this failed
fixture as evidence until its owner confirms all spawned processes have exited
and completes review; only then may the owner remove that exact disposable root.
Do not move its files into an operator workspace or retry enrollment as recovery.

This is focused evidence, always `qualified:false`. Native fresh bootstrap,
protected local-operator auth, Windows producer qualification and the independent
packaged Admin journey remain separately reported gaps. Supplying a function
hook does not itself prove a browser journey.

## Trusted controller interface (#2317)

The module exports:

```
runSetupAcceptance(bin, { onInitialized, onRestart } = {})
```

Each supplied function receives `{ api, observer, admin }` once: after genuine
enrollment and gateway launch while Broker is live, then after a real Broker
unavailability check, private Broker restart and gateway restart. Both initialized
gateways receive the matching private Broker read enrollment; that credential
never reaches a callback. Credentials remain in memory and never enter CLI arguments,
the policy worker or responses. The controller imports its trusted Chromium
module explicitly; no environment-selected import is supported. Each callback
must bound and close its own browser in `finally`. A hook failure fails the
receipt and retains fixture evidence; this module owns gateway/Broker cleanup.
The independent controller records its actual browser proof separately.
