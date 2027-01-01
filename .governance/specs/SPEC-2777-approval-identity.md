# SPEC-2777: Approval identity binding

Active / Development. Issue #2777.

S1. Service approval accepts optional paired `publisherId` and `fingerprint` as
expected identity, in addition to existing approval fields. Both must be nonempty
strings when supplied. Legacy requests without either remain supported.

S2. Compare both values with the current projected service identity before any
approval or audit mutation. Reject missing, partial, or changed identity; return
current approved service identity on success. Explicit client consent remains a
client obligation. No change to roles or existing expiry/revocation checks.

S3. Test matching, mismatched, partial and absent identities, and verify rejected
requests leave state unchanged.
