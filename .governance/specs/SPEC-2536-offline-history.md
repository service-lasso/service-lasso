# Development · #2536 · Offline audit and Inbox

## C1 · Stopped reader
Extend #2425 v5 under #2467 and #2379. Keep previous scopes unchanged.
Under one exclusive lease read the committed head, expose only existing
digest-addressed audit and retired receipt reads, and recheck the head.
Require the production audit chain and retained-key validation, correlate
recent rows including stdin metadata, and verify Inbox epoch and linked
detail identity with the production decoder. No recovery, reset, launch or
activation authority. Do not expose private input, file content or paths.

## C2 · Evidence
Use generated stopped workspaces with real stdin, operator and Inbox history.
Prove current reads, missing or altered segments, inconsistent checkpoint
and mismatched observations fail closed without state mutation. Preserve
separate enrollment, catalog, host, adoption and publication gates.
