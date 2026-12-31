# Native service stdin

Active #2476 under #2268 and #2379.

## D1 · Owned writes
Direct stdin is separate from terminal input. Only explicit opt-in creates
a channel at launch. Bind each write to the live owned instance. Bound input
to 2,048 UTF-16 units, refuse blank or NUL, append a missing LF, return actual
byte count and LF disposition. Backpressure, broken pipes, stopped instances
and unsupported platforms fail closed without blocking teardown or poisoning
the owner protocol. Never replay uncertain writes. Do not log payloads.

## D2 · Integration
Require current authenticated authority and current service generation.
Advertise availability only while attached. Match log-info and POST stdin
contracts, status, byte counts and metadata-only audit. Exercise negative
authorization, invalid input, restart, pressure and actual child delivery.
Track platform limitations explicitly until verified on each supported host.
