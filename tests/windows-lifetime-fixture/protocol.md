# Private fixture protocol

This protocol is internal to the separately invoked #2746 fixture. It is not a
production process identity or an output format. The fixture owner creates a
fresh random 32-byte key and 16-byte invocation value for each attempt. The
two observation endpoints are distinct and bound to the two owned processes.
The key, invocation, lifetimes, frames and tags must not be logged or stored as
evidence. A successful comparison is reported only as `match`; every uncertain
or unsuccessful comparison is `unavailable`.

An observer obtains the process ID and creation time from the handle it already
holds. Its 12-byte private lifetime input is the unsigned process ID as four
little-endian bytes followed by the Windows creation FILETIME as eight
little-endian bytes. The lifetime tag is HMAC-SHA256 with the attempt key over
ASCII `service-lasso/2746/lifetime/v1`, a zero byte, and those 12 bytes. The
process ID alone cannot establish identity; the creation time binds the held
lifetime. A failure to obtain either value produces no frame.

The fixed 85-byte frame is ASCII `SLF1`, a one-byte role (1 for bootstrap,
2 for inspector), the 16-byte invocation, the 32-byte lifetime tag, and a
32-byte HMAC-SHA256 of ASCII `service-lasso/2746/frame/v1`, a zero byte and
the preceding 53 frame bytes. Each endpoint accepts exactly one complete frame
from its own process. The owner checks both MACs, roles, invocation, complete
inspector attempt, deadline, process custody and cleanup before comparing tags.
Wrong, duplicate, interrupted, late, missing or malformed frames refuse. An
observer must not wait for a reader or change the underlying operation's result.

The classifier test uses synthetic lifetimes only; it does not establish that
native handles, transport, timing, non-inheritance or cleanup satisfy the spec.

The forced composition also sends two pipe canaries through the bootstrap's
fixture-only inherited handle list. The bootstrap marks them non-inheritable,
closes its copies after creating the pinned managed child, and signals readiness.
The parent observes the corresponding closed pipe ends, then acknowledges on
the private section. Before publishing its frame, the asynchronous worker
rechecks that the original held child handle is still live and has the same
private lifetime. Thus a match requires the child to have remained live through
the canary observation. The actual section/event flags and their absence from
the exact managed-child whitelist are separately checked; the canaries do not
independently prove the identity of those actual endpoints.
