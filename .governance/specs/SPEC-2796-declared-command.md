# Development · #2796 · Declared payload-free scheduled commands

## C1 · Bounded admission and custody

Under #2472, #2381 and #2379, connect only a confirmed command action to the
existing cooperative owner when an enabled declared schedule is selected and
its parameters match exactly. Preserve the existing pinned literal command,
owner authentication, independent declaration permission, state, retention,
replay, cancellation and dispatch revalidation. Carry owner-selected workflow
and schedule identifiers into the child metadata. Keep manual dispatch and
workflow behavior unchanged. Handler selection, external occurrences and
private references remain separately owned by #2468, #2471 and #2461.

## C2 · Proof and limits

Use new isolated generated fixtures to verify recurring real effects, request
and observer denial, admission/restart deduplication, cancellation and cleanup,
and refusal before readiness by the pinned prior reader. Preserve the original
#2472 driver and unsupported inventory; no product release or live state.
