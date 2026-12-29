# Development · #2644 · Effective startup settings

## S1 · Existing native authority
GET /api/runtime/settings/startup returns the effective native setting
with schema service-lasso.runtime-startup-settings.v1. Require the same
authenticated HTTP reader as fleet availability. Use the existing live
owner, reject unavailable custody and stale service inventories, and never
collect a service snapshot or probe a child. Do not emit history or paths.
Return no-store. No direct mutation, new grant or settings migration.

## S2 · Compatibility evidence
Compare both explicitly set values with the previous settings reader.
Missing native state and mismatched catalog bindings remain off under
the existing Rust opt-in contract. Do not import the previous missing-file
default of true. Exercise authorization, refusal, guarded updates and
restart in disposable catalogs. No live state, release or adoption.
