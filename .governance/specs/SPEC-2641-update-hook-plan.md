# Development · #2641 · Guarded update hook plan

## P1 · Sealed inputs
Under #2552 and #2268 bind the four update phases in the order used by
the existing installer. Use existing phase digests from the prepared
executable inputs. Keep missing phases distinct from invalid declarations.
Exclude restart phases and operator-authored commands. Recheck all phase
bindings at each boundary and stop on drift. Do not expose private inputs.

## P2 · Outcome order
After the parent has stopped the service, run preUpgrade if present.
A block invokes rollback then onFailure without extraction. Otherwise wait
for the parent. Extraction failure follows the same failure path. Only after
the parent has completed installation and any restart may postUpgrade run.
Its block also takes the failure path. A blocking result in rollback still
allows onFailure. Preserve failure if both succeed. Reject reordered, repeated
or terminal transitions, and never convert an uncertain result into success.

## P3 · Proof boundary
Compare generated phase effects and summaries with the previous evaluator.
Exercise absent phases, pre/post blocks, extraction failure, rollback block,
drift, one-shot transitions and ordering. Keep actual hook execution confined
to generated tests until durable parent claims and interrupted recovery are
integrated and separately reviewed. No new public authority, storage,
runtime activation, release or migration.
