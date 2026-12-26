# Previous-writer profile return

Active #2489 under SPEC-2286 R3 and SPEC-2379 I4.

## A1 · Private rehearsal
Generate a fresh disposable Linux x64 workspace and use actual native
provisioning and a real catalog-pinned Broker. Use the unchanged prior
writer only when the owner is stopped. Verify acknowledged profiles with
new salts and matching private values, deny superseded material, deny an
old session on restart, and check token and password login, logout and
reopen. A well-formed but mismatched profile must never issue a session or
silently replace authority. Preserve both old and new profile bytes for
independent checks during the rehearsal.

## A2 · Boundaries
Keep generated inputs private. No live roots, external user identity,
production adoption, changes to trusted catalogs or automatic selection.
No returned credential, session or protected payload in public evidence.
Retain failed private trials. Count only authenticated flows under the
same real peer identity, separately from full protected legacy enrollment,
ledger replay and cross-platform qualification.

## A3 · Session response cache policy
The initial return trial observed a successful logout without Cache-Control.
Require no-store on the authenticated logout reply and the repeated logout
denial, retaining existing HTTP status, payload and revocation behavior.
Exercise this on the ordinary gateway and the managed profile journey.
