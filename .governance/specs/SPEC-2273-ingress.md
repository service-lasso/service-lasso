# Automated trusted ingress #2273

Active under #2248 and SPEC-2202 R5. Use a generated loopback authority
and actual previous-owner request policy. Preserve the packaged Admin
internal proxy, trusted ingress, user/actor, workspace, roles and client
address facts. Never authorize a request from marker headers alone.
Do not enable implicit local root or let an invalid ingress identity fall
through to token authority. Direct native Admin sessions remain distinct.

The bounded initial profile is opt-in viewer access to GET /api/services
on IPv4 loopback. Only the local launcher selects an Ed25519 verifier and
workspace ID. Pin a fresh launch challenge, exact authority, target, user,
workspace, client, viewer permission, short expiry and one-use request ID.
Use an established signature verifier. Keep replay state bounded and
independent of the replaceable policy worker. Never pass assertions to the
worker. Exercise success, invalid/missing/duplicate/conflicting facts,
expiry, replay, revocation by relaunch and denial of every other authority.
This adds no deployment trust, write or remote process permission.
Keep packaged issuer integration and all other role profiles unqualified
until separately exercised. No live accounts, release or default change.
