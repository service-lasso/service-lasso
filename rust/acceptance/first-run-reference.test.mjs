import test from "node:test";
import assert from "node:assert/strict";
import { acknowledged, denied, publicReveal } from "./first-run-reference.mjs";

const identity = { token: "generated-token", password: "generated-password" };
const fields = {
  pending: true, username: "local-operator", vaultPath: "runtime/local-operator",
  vaultFieldNames: ["LOCAL_OPERATOR_USERNAME", "LOCAL_ADMIN_TOKEN", "LOCAL_OPERATOR_PASSWORD"],
};
test("first-run compares only safe, exact public fields", () => {
  const firstRun = {...fields, ...identity};
  assert.deepEqual(publicReveal({firstRun}), fields);
  for (const change of [{pending:1}, {extra:true}, {password:identity.token},
    {token:""}, {vaultPath:"other"}, {vaultFieldNames:[]}]) {
    assert.throws(() => publicReveal({firstRun:{...firstRun, ...change}}));
  }
});
test("acknowledgement requires durable marker, denial cannot reveal credentials", () => {
  acknowledged({firstRun:{pending:false,credentialsAcknowledged:true}});
  for(const firstRun of [{pending:false}, {pending:false, credentialsAcknowledged:1},
    {pending:false, credentialsAcknowledged:true, ...identity}]) {
    assert.throws(() => acknowledged({firstRun}));
  }
  const error = "first_run_not_pending";
  denied({error},identity);
  for(const value of [{error:"other"}, {error, firstRun:null}, {error, extra:[identity.password]},
    {error, nested:{message:identity.token}}]) assert.throws(() => denied(value,identity));
});
