// No receipt is valid until all three independent suites have torn down.
import { evidence } from "../api/tests/evidence.mjs";
import assert from "node:assert/strict";
import { isAbsolute } from "node:path";
assert.ok(isAbsolute(process.argv[2]));
console.log = console.error;
for (const suite of ["contracts", "client", "drift", "guarded"])
  await import("../api/tests/" + suite + ".mjs");
const receipt = evidence();
assert.ok(receipt.denied.includes("service_lasso_start_service"));
assert.ok(receipt.denied.includes("service_lasso_audit_search"));
process.stdout.write(JSON.stringify(receipt) + "\n");
