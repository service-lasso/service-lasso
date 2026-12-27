# Development · #2593 · Enrolled startup health

## B1 · Current setup
Extend #2591 to the enrolled profile. Only for a waiting exact health read,
check the current protected setup state on the same owner. Apply the normal
setup refusal to missing or invalid enrollment before any policy exchange.
Keep protected credentials and mutable runtime state outside the callback.
Preserve owner shutdown, caller binding, FIFO order and live-worker checks.

## B2 · Proof
Use a real disposable catalog Broker in a generated Linux workspace, start
a service with a stalled HTTP response, observe public health before the
launch rolls back and prove normal restart. Re-run setup denial, ordered
mutations, worker replacement and shutdown checks. No socket cleanup change,
new trust authority, longer timeout or production cutover.
