# #2678 · Default service discovery

## D1 · Public metadata
Under #2248 and SPEC-2283 P2 match the ordered reference bootstrap list in
the read-only capability projection. Mark only exact discovered members,
including disabled entries. Do not insert absent services into the
inventory. This does not authorize installation, adoption or any writes.

## D2 · Verification
Compare the full baseline object on isolated mixed reference and native
catalogs and prove absent defaults, disabled members and non-members.
Keep the runtime independent of JavaScript. Require red before correction,
locked tests, strict lint and protected review. No default or release change.
