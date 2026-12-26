# SPEC-2468 · Native platform action selection
Active under #2278 EXEC-2, #2381 S2, #2340, #2348 and #2379.

## A1 · Selection
Use the existing Rust platform selector and parser. Match the reference
host key then default, with an empty host value suppressing default. A
selected commandline takes precedence over command and args. Preserve the
direct action modes exercised by the unchanged run API. A handler without
a matching line has no implementation here. Never change workflow or
built-in routing, infer an executable or interpret a handler name.

## A2 · Authority
Only accept a selected executable matching the exact service program
already admitted and pinned. Keep literal argument validation, native file
checks, service state, permission, owner, source, manifest, private payload
and restart checks. No dynamic substitution, provider fallback, shell,
PATH resolution or request-controlled argv. Unsupported bindings stay
explicit. Confirmation and authorization precede claims.

## A3 · Evidence
Compare selection and parsing to the unchanged TS reference. Exercise
real manual and scheduled gateway effects, replay and restart, prior
reader, cancellation, private reference, incorrect pin, wrong program,
invalid syntax, permission and source drift. Keep remaining provider,
substitution and platform coverage gaps open. Use generated fixtures only.
