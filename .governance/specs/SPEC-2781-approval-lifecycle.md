# SPEC-2781: Certificate-bound approval lifecycle

Active / Development. Issue #2781; depends on SPEC-2777 and reconciliation with #2779.

S1. Approval state applies only to the publisher and certificate identity that
was approved. A changed service publisher or certificate requires fresh explicit
approval unless a supported verified rotation establishes the replacement.

S2. Preserve approval method, audit, scope, expiry and revocation behavior.
Existing persisted approval records without enough identity evidence cannot
silently authorize a different certificate.

S3. Exercise inventory refresh, same-identity continuity, changed publisher,
changed fingerprint, explicit reapproval and supported verified rotation, using
functional state and gate tests. Integrate only after #2777 and reconcile with
#2779's producer semantics.
