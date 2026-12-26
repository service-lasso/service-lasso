# Development · #2497 · Broker event continuity

## E1 · Metadata contract

Under #2274 and #2266, support only the fixed enrolled GET /v1/events read,
using the existing client time, response size and concurrency limits. Admit
only known filters and bounded decimal paging. Require the pinned response
envelope, closed row fields, explicit metadata-only safety and consistent
paging. Reject unsafe or malformed upstream responses without echoing them.
This is a changing offset feed, not a snapshot or push subscription.

## E2 · Gateway and proof

Check the literal and encoded operations/events alias at the worker and
supervisor. Reauthorize each page and refuse invalid or ambiguous requests.
No caller-selected host, path, body or headers. Compare disposable reference
filter handling with the actual pinned Broker, including disconnect, page
resumption on a quiescent feed, logout, absence and restart. Verify cleanup
and denial examples. Keep unsupported filters and hosts explicit. Require
independent review, normal checks and postmerge proof. No live data or release.
