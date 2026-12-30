# SPEC-2746 · Pre-target Windows lifetime fixture

Development #2746 under #2463 and #2379. This is a new, isolated diagnostic fixture; it neither changes shipped helpers nor attributes historical failures.

## L1 · Bounded two-sided observation

Build private fixture-only variants from the exact pinned native bootstrap and managed inspector source after verifying the existing Windows compiler/provenance recipes. Insert narrowly checked fixture hooks into generated temporary copies, never the shipped source or artifacts. The bootstrap hook observes only its existing `CreateProcessW` managed-child handle after successful creation; the inspector hook observes only the provisional descendant handle and creation time already acquired by its actual query on a completed descendant partial-copy failure. Open no additional process and do not infer ownership from a PID alone.

A fixture-owned native parent provisions a fresh per-invocation key and separate authenticated channels for the two exact children. The endpoints, writer copies and process handles are invocation-bound; no raw identity, command line, key or comparison token enters environment variables, public output, durable evidence, or managed child data. Use a standard keyed digest over a fixed domain and canonical private lifetime values obtained from those existing handles, never a new cryptographic primitive. Only a completed inspector attempt correlated to its own frame may be compared. Match classifies that exact managed-launcher lifetime in that fixture; absent, late, nonmatching or ambiguous observation is `unavailable`, not an attribution to another process. No result proves cause or a production fix.

## L2 · Isolation, timing and teardown

Private endpoints must not be forwarded through the bootstrap's standard-handle whitelist. The harness must establish and verify non-inheritance in the managed child. Observation is bounded and asynchronous: neither a missing key/channel nor a slow or malformed observer may delay or change the original inspection decision, retry budget, deadlines, target admission, or cleanup. Cross-invocation records, duplicates, malformed/truncated messages and stale/reused lifetime identities fail closed. Teardown joins the invocation's own observers and confirms handle closure and child disposition; uncertain cleanup invalidates the result and retains evidence without force-adopting a process. Wipe transient keys and tags.

## L3 · Native proof and boundaries

A separately invoked Windows fixture job uses the existing pinned Visual C++/Windows SDK and .NET Framework compiler verification workflows; identify source hashes, generated hooks, compiler/toolchain provenance and exact revision. Preserve the complete original lifecycle/containment suites and their required checks unchanged. Exercise actual generated bootstrap/inspector composition and exact handle routing plus equal/different/reused identities, cross-invocation, missing/late/duplicate/malformed/forged frames, interrupted writer, backpressure/deadline and cleanup-failure controls. Verify the managed child cannot access fixture endpoints or data. Emit only closed match/unavailable/phase outcomes and bounded failure categories. Non-Windows source/unit checks cannot substitute for native Windows execution.

Design and native-composition viability require independent review before implementation. Evidence must distinguish deterministic fixture effects from a naturally reproduced partial-copy failure. No live target, new process access, new process-control policy, deadline changes, release or deployment.
