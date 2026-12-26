# Development · #2559 · Managed login admission

## F1 · Validate before dispatch
A managed local password form requires exactly method, username and
password, the existing trimmed local operator name and nonempty password.
Malformed inputs return 400 before Broker contact. Never retry the login,
weaken credential checks or publish inputs. Preserve the existing actor,
token, setup, origin and audit boundaries.

## F2 · Proof
Use fresh unavailable and initialized Broker states and actual browser
transitions. Require the same audit sequence and status for admitted
requests, plus explicit refusals for malformed requests before enrollment.
No live accounts or production switch.
