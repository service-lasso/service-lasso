# Authenticated service metadata and return to previous reader (#2297)

Active extension of SPEC-2202 R5/R7 under #2270 and #2287. Match
GET /api/services/meta and PATCH /api/services/:id/meta. The supervisor
owns metadata under its exclusive workspace lease. Allow observation by
observer and owner, changes by owner only. Refuse unknown members, invalid
types and stale revisions. Derive the actor from authentication. Never store
or reflect caller-provided reason or actor text. Retain a bounded history
of changed fields and provide safe duplicate protection. Do not write to
immutable catalog inputs. Persist updates through gateway restart.

Prove the wire shapes against the existing reference helpers. Use real
gateway HTTP requests with generated identities and a disposable catalog.
Prove old-reader rollback of accepted, representable edits in the migration
rehearsal. Never silently discard independent lifecycle writes, credentials
or audit history. Preserve the existing strict refusal when a write cannot
be mapped. This does not authorize live adoption or a default change.
