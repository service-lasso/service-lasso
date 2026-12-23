# Service database migration and write-preserving rollback (#2285)

Active SPEC-2202 R7, #2209. The checked-in Echo services declare SQLite
event data in ECHO_DB_PATH. Exercise that exact service and schema before
admitting a database migration. Inventory catalog declarations and report
unsupported data explicitly. Never adopt an unknown file, schema, sidecar,
active writer, or redirected path. Scope this driver to disposable Linux
roots created by the automation. No live workspace arguments.

Under exclusive native workspace custody and stopped service ownership,
copy a bounded, integrity-checked SQLite snapshot to a separate native
location. Keep the original and immutable backup. Start the catalog Echo
release through the native supervisor. Exercise reads plus a new event,
then stop it and verify database integrity and preservation of every
original row. Restore into an isolated previous-owner copy for old-reader
verification including the new event. Refuse corrupt, conflicting,
uncheckpointed and unsupported sources. Preserve failed proof roots and
require successful cleanup and machine-readable evidence. No publication,
default switch, database conversion outside this supported format or
production cutover.
