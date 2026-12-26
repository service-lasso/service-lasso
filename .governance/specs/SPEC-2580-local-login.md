# Development · #2580 · Local authentication response

## A1 · Response parity
Under #2248 and #2269 restore the safe contract version, loopback request
and current policy for successful local token and password sign-in. Keep
the login actor limited to authenticated, kind and actorId as the reference
route does. Preserve distinct observer identity, no-store, audit before
issuance, private role checks, denial, session revocation and expiry. Never
expose the supplied credential. Reuse verified managed policy under existing
custody. No new grants, transport, external trust, credential store or
production activation.

## A2 · Automated checks
Compare real generated reference and native local login projections before
and after acknowledgement and reopen. Require malformed and denied login
coverage, session-authorized reads and actual Chromium with generated
fixtures. Check the direct token profile separately. No installed Admin,
remote policy, full API coverage or release claim.
