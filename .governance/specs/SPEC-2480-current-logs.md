# Current-run log reads and search

Active #2480 under #2274, #2248 and #2379.

## L1 · Redacted current window
Use only the current owned process capture, in observed order. Refuse loss
or unsupported sources instead of numbering partial output as complete.
Project builtin default/stdout/stderr selections with one-based line numbers,
backwards chunk cursors, forward case-insensitive search and bounded limits.
Use existing redaction and logical names. No filesystem reads from requests,
private paths, guessed archives, invented records or synthetic timestamps.

## L2 · HTTP and proof
Authorize reads privately before retrieving text. Keep queries and output
out of worker frames. Respect session fences, protected workspaces and
the existing stdin attachment contract. Exercise actual child output,
both HTTP implementations, stream filtering, invalid selectors, search,
paging, pressure, missed data and logout. Keep push transports, archive
continuity, unsupported hosts and full HTTP qualification separate.

### L2 gateway owner integration (#2480)
Handle these exact GET endpoints inside the native owner, before any private
capture is sent to the API worker. Require current admin or live admin-session
authority for reads/search; current observer authority may access info only.
Anonymous requests refuse.
Reject malformed selections and unsupported sources, return 404 for unknown
services, and project the existing L1 bounded/redacted window. Do not infer
archive continuity or return raw owner snapshots. Preserve truthful stdin
capability metadata: until #2476 D2's HTTP write integration exists, advertise
unavailable rather than implying an attached HTTP stdin channel. Maintain the
same current session fence at dispatch and session logout behavior.

Verify generated actual child stdout/stderr, ordering, filtering, paging,
search, dropped-window refusal, invalid inputs and auth/session denial against
the single canonical `current-logs.mjs` maintained with #2675. Runtime/hosted
and reference comparisons remain distinct from unit evidence.
