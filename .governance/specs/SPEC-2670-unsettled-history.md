# Development · #2670 · Stopped lifecycle export admission

## S1 · Refuse unresolved ownership
Under #2287 and #2646 require service history to be free of suspended
services and retained native operation receipts without a final outcome.
Check the same leased generation before projecting either short or sealed
actions. Never infer completion from the absence of a running child.
Keep previous-reader shape, normal runtime and storage contracts unchanged.

## S2 · Generated verification
Reproduce on a generated native workspace with a complete, valid action
chain. Verify unresolved receipts and suspended services independently
refuse without state changes. Recheck successful short and sealed projections,
prior rejection controls and available integrated previous-reader trials.
No production data, recovery authority, release or activation.
