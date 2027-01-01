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


S4. The native owner must durably retain an explicitly approved publisher and
certificate identity, method and associated trust decisions across a clean
owner restart and retained-supervisor recovery. Reload the same identity only;
a changed publisher or fingerprint remains awaiting explicit approval unless
a separately supported verified rotation establishes it. Inventory-provided
labels, display values, a missing identity or a prior approval for another
identity cannot create approval. Preserve publisher/service scope, revocation,
expiry and audit behavior.

S5. Bind durable trust changes to the native owner's existing exclusive lease
and generation. A success response or startup auto-approval must not be
reported as durably effective until its validated state transition is committed;
failed, partial, corrupt, unsupported or ambiguous storage must fail closed
without silently replacing existing records or approving from inventory.
Denied admission must not create an intent or approval; a failed execution must
not create reusable approval, and an ambiguous effect remains fenced. Preserve existing unbound records
without treating missing identity as authority. Exact versioned storage,
recovery and compatibility require distinct design review before code.

S6. Exercise manual and supported automatic approval, same identity after
clean restart and retained-supervisor replacement/recovery, changed identity
refusal and explicit reapproval, absent/invalid storage, commit failure and
separate service/publisher state. Verify real gateway API and client readback
against the same stored identity, preserving original #2779 failure evidence.
The older combined Linux observation is not proof of root cause or of a fix;
#2777 must land before #2785 integration, and native host checks remain required.


S7. For per-request `autoApprove`, after all preflight and authorization pass,
a durable scoped pending intent may bind the exact request, actor, service,
publisher, fingerprint and owner/inventory generation. The intent is not a
reusable approval and authorizes only that admitted operation. Renew the
lifecycle decision against the committed owner generation before effect.
After confirmed successful effect, atomically finalize the explicit approval
and audit; a denied or failed operation yields no reusable approval. An
ambiguous effect or uncertain commit fences further admission until owned
process stop/exit and explicit reconciliation; never blindly replay. Exact
intent schema, idempotency, recovery, generation handling and response
semantics require independent design review and real gateway proof.
