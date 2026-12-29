import assert from "node:assert/strict";
import test from "node:test";
import { PrivateJsonError } from "../../dist/runtime/security/private-json.js";
import { privateWriteFailureStage } from "./setup.mjs";

test("private write diagnostics expose only approved error codes", () => {
  assert.equal(privateWriteFailureStage(new PrivateJsonError("private_state_acl_failed", "PRIVATE"), PrivateJsonError),
    "protected-broker-private_state_acl_failed");
  assert.equal(privateWriteFailureStage(new PrivateJsonError("PRIVATE", "PRIVATE"), PrivateJsonError),
    "protected-broker-private-json");
  assert.equal(privateWriteFailureStage(new Error("PRIVATE"), PrivateJsonError), "protected-broker-private-json");
});
