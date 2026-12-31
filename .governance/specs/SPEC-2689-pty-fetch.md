# Development · PTY helper download evidence · #2689

Job 161367279201 reported three pty_fetch failures. Their cause is unknown.

## P1 · Closed observations

Retain SPEC-2193 and the v1 record. Keep pty_fetch for a rejected request.
For non-successful responses distinguish 403, 404, 429, server errors and
other HTTP responses with literal download stages. A 403 alone does not
establish rate limiting. Never project body, URL, header or error text.

## P2 · Unchanged staging

Keep one request per asset, timeouts, pins, digest and failure propagation.
Exercise the real helper with controlled responses and a rejected request.
Check report round trips, unknown-stage refusal and isolated release staging.
No product runtime or release change.
