# Development · #2521 · Single-run Broker acquisition

## A1 · Shared artifact only
Under #2244 and #2379, the Linux x64 controller owns a fresh private
temporary parent. Only the five sequential Broker consumers receive that
explicit parent. Every workspace, identity, service catalog, credential
and process remains private to one fresh child. Only the pinned public
Broker payload cache is shared. Standalone runs retain cold defaults.
No ambient opt-in, automatic change to source, login or product code.

## A2 · Admission and custody
Require generated canonical owned private directories. The two Rust
examples may use a sibling cache only under this restricted parent.
Retain normal installer, checksums, executable digest, warm verification,
and offline recheck. Keep any failed or unexpectedly populated parent for
diagnosis. Delete approved cache only after all consumers terminate and
succeed. Never suppress rate limits, reuse it across runs or mutate live
data. Test real cold/warm use, cache identity, refusal and teardown.
