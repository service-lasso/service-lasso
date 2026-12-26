# Development · #2517 · Prepared checkout start

## P1 · Bounded actor entry

For #2454 B2-B3 on the existing single leased supervisor only, use B1's
fixed order and setup gate with generation-bound admission. Require an
explicit checkout caller, disabled durable autostart, already verified
configuration and installed inputs. Refuse unresolved setup, stale state,
disabled/missing dependencies or implicit additional launches. This is a
process-only operation and confers no CLI, network or acquisition authority.

## P2 · Transaction

Keep prior desired and suspended sets unchanged through all launches.
Reuse existing pre-spawn phases, owned handles, custody and readiness.
Never create missing configurations. Validate the full plan and recheck
readiness before one atomic desired commit. On late failure stop new
owners only, in reverse. A physical kill must leave no new desired roots
before commit. Reopen through the existing custody fence, never by PID.

## P3 · Proof

Use actual private workspaces and native daemons for ordering, preexisting
owner, disabled autostart, stale revision, late port failure, successful
commit and hard kill with fresh reopen. Verify missing files remain absent.
Keep unprepared installation, setup and configuration compensation and
installed default selection explicitly outside this slice. No publication.
