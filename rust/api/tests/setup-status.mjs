import assert from "node:assert/strict";

// Jobs are queried through the real SDK. Never accept a replay as the only
// witness: the original record must already exist when the new owner starts.
export async function setupStatus(call, foreign, service, previous) {
  const page = await call("list_operations", { limit: 100 });
  const rows = page.operations.filter(row => row.action === "setup_step_run");
  assert.equal(rows.length, 1);
  const [row] = rows;
  assert.match(row.operationId, /^mcp-operation-[a-f0-9]{8}(-[a-f0-9]{4}){3}-[a-f0-9]{12}$/);
  assert.deepEqual(row.targetIds, [service]);
  assert.equal(row.status, "succeeded");
  assert.equal(row.outcome, "succeeded");
  assert.equal(row.progress, 100);
  assert.equal(row.cancellationSupported, false);
  assert.ok(row.completedAt);
  if (previous) assert.deepEqual(row, previous);
  const query = { operationId: row.operationId };
  await foreign("operation_status", query, true);
  const late = await call("cancel_operation", query);
  assert.deepEqual(late.cancellation, { result: "too_late", terminal: true });
  assert.deepEqual(late.operation, row);
  assert.deepEqual((await call("operation_status", query)).operation, row);
  return row;
}
