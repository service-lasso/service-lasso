# Development · Windows managed terminal backend (#2608)

## W1 · Existing process authority
Implement a dormant Windows ConPTY backend in rust/process/src/pty_windows.rs.
Own the original pseudoconsole and synchronous input/output pipe handles; do not
attach to an arbitrary process or adopt a PID. Reuse the existing unnamed,
kill-on-close Job Object boundary. Create the native process suspended with JOB_LIST assigning that same held
Job at creation, verify exact Job membership before resuming its original
thread, and retain original handles. Never fall back to an unowned launch.
Retain all original objects and block further admission on unconfirmed cleanup;
only a positive original exit plus empty Job may release that quarantine.
Keep the ordinary std::Child launch path unchanged. Shared custody, custodian,
protocol and Cargo changes require coordination with the integration owner.
SourceBinding is separately owned by #2610 and remains a prerequisite.

## W2 · Bounded I/O and teardown
Resolve ConPTY APIs from the already loaded system module and refuse unsupported
hosts. Use flags zero, independent output draining and serialized bounded input.
Only v2 may admit 1..48000 input bytes; one attempt, no resend after partial or
uncertain delivery. Preserve all other interfaces and their existing bounds.
Resize is tied to the held console and validated geometry. Stop the original
job, drain output concurrently with pseudoconsole closure, and require actual
pipe EOF, writer completion, original child exit and zero active job processes.
ClosePseudoConsole return alone is not EOF or proof of process drain. Handle
loss and ambiguous teardown must remain explicit refusals, never success.

## W3 · Evidence and activation
First test private generated native fixtures for real ConPTY input/output,
resize, backpressure/partial writes, interruption, supervisor loss and complete
child-tree drain. Preserve failed generated roots and exact binary/host pins.
Windows GNU cross-compilation and Linux tests are compile/regression evidence
only. Keep HTTP/TUI terminal support unavailable until #2551 and #2610 compose
with the backend and actual native Windows HTTP and TUI journeys pass. No new
credential, storage, launch policy, release or catalog authority is introduced.

## API basis
Microsoft ConPTY creation and session documentation requires synchronous pipes
and independent servicing; closure behavior differs across Windows versions.
- https://learn.microsoft.com/en-us/windows/console/createpseudoconsole
- https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session
- https://learn.microsoft.com/en-us/windows/console/closepseudoconsole
