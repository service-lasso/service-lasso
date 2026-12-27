# Development · #2601 · Loopback UDP readiness

## U1 · Fixed declared endpoint
Under #2268 and #2587 accept only numeric IPv4 loopback 127.0.0.1, fixed
declared service ports and bounded literal send/expect strings (1024 bytes
each). Refuse mixed address forms, ambient expansion, endpoints with dynamic
allocation and undeclared hosts. Bind each distinct UDP port in preflight
before launch, retaining existing TCP constraints. Only launch can release
the reservation for the child. This does not establish packet provenance
or authorize network targets outside a declared local service.

## U2 · Owned probes
Use one connected socket per attempt, exact-byte match including length,
monotonic deadlines and one nonblocking receive per readiness turn.
Retain live observation limits, ordered retries, optional semantics,
owner cancellation, process exit checks, and rollback. No detached work.
Compare actual generated fixtures against the previous checker, test
invalid shapes, silence, delayed cancellation, extra bytes, retries,
conflicting reservations, restart and owned cleanup.
