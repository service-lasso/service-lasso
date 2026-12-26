# Linux terminal custody (#2329)

Active under #2268, SPEC-2202 R3 and R5.

1. An explicit private launch selects a Linux PTY for a trusted launch
   specification. Keep ordinary launches and task stdin unchanged. Establish
   the controlling terminal and owned session before exec. Retain the existing
   lease, group teardown and orphan reaping. No adoption by numeric PID.
2. Only the private terminal owner can request bounded input, resize or
   bounded output. Keep bytes out of ordinary status, logs and audit. Reject
   invalid dimensions, empty or oversized input, blocked writes and unsupported
   hosts. Preserve shutdown responsiveness under backpressure.
3. Prove dimensions, input, output limits, teardown, owner loss and a
   catalog-selected Echo TUI with private disposable state. No ambient PATH.
   Keep API grants, browser attachment, Windows and macOS parity, lifecycle
   admission and database handover independently gated. No live workspace,
   release or default switch.
