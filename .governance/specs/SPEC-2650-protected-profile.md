# #2650 · Settled previous operator profile

## P1 · Generated source only
Before #2286 preflight or publication, require the eight fields from the
previous acknowledged profile writer. Require version 1, typed forceSso,
canonical UTC milliseconds, distinct canonical 16-byte salts and canonical
32-byte digests. Refuse an unacknowledged, legacy-ambiguous or extra field,
and any first-run or pending sibling, including dangling redirects. Keep
all bytes private. No write, login, live adoption or new trust authority.

## P2 · Proof
Run the previous generator and reader, exercise malformed and re-inventoried
profiles, unsettled siblings, and verify restoration before the positive
return. Retain #2489 as separate real peer and revocation evidence. Shape
alone cannot establish a credential match or a valid authority.
