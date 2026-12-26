# Browser session revocation during policy exchange

Active #2475 under #2379 I1 and #2415.

## S1 · Admission
Identify browser-authenticated calls at the trusted HTTP boundary. Reject
queued or retried browser calls whose exact session no longer has the same
role. Recheck after the worker responds and before consuming the decision.
Never pass session material to policy or log it. Preserve direct credentials,
trusted ingress, internal work, stdio MCP and delayed-effect checks.

## S2 · Proof
With a real API decision held in transit, revoke the browser credential.
Require a denial on runtime preview and set-autostart execution, unchanged
policy on subsequent reads and reopen, and a successful direct control.
Exercise real isolated workers and keep test synchronization out of product
code. Include a healthy browser control and retain prior failure evidence.
