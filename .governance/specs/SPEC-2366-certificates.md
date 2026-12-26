# Active certificate inventory · #2366

## CV1 Public metadata
Authenticated workspace readers can request GET /api/operator/v2/certificates without parameters. Core reads only the two fixed public @localcert files under the discovered provider, refusing links, nonregular and oversized files. Return only kind, status, days remaining and public algorithm. Omit identity, path, key, raw errors and certificate data. Absent provider returns an empty list. Invalid or missing files are unavailable.

## CV2 Lab display and proof
The Rust Infrastructure view admits only bounded, unique, coherent rows from Core #2366. Show real lifetime, expired, pending or unavailable without simulated renewal. Test projection, error boundaries, auth and terminal display across Core #2366 and TUI #365.
