// Generated reference material stays inside the controller and its own store.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { writeLocalOperatorAuthState } from "../../dist/runtime/auth/local-auth-store.js";
import { fixture } from "./http-fixtures.mjs";

const first = "/api/runtime/auth/first-run";
export function publicReveal(value) {
  const row = value?.firstRun;
  assert.ok(row && Object.keys(value).length === 1 && Object.keys(row).length === 6);
  assert.ok(row.pending === true && row.username === "local-operator");
  assert.ok(typeof row.password === "string" && row.password.length > 0 &&
    typeof row.token === "string" && row.token.length > 0 && row.token !== row.password);
  assert.ok(row.vaultPath === "runtime/local-operator" &&
    JSON.stringify(row.vaultFieldNames) === JSON.stringify([
      "LOCAL_OPERATOR_USERNAME", "LOCAL_ADMIN_TOKEN", "LOCAL_OPERATOR_PASSWORD",
    ]));
  return {pending:row.pending, username:row.username, vaultPath:row.vaultPath, vaultFieldNames:row.vaultFieldNames};
}
export function acknowledged(value) {
  assert.ok(value?.firstRun?.pending === false && value.firstRun.credentialsAcknowledged === true &&
    Object.keys(value).length === 1 && Object.keys(value.firstRun).length === 2,
    "first-run acknowledgement contract");
}
export function denied(value, identity) {
  const serialized = JSON.stringify(value);
  assert.ok(!serialized.includes(identity.password) && !serialized.includes(identity.token),
    "private material after acknowledgement");
  assert.ok(value?.error === "first_run_not_pending" && !Object.hasOwn(value, "firstRun") &&
    !Object.hasOwn(value,"password") && !Object.hasOwn(value,"token"),"post-acknowledgement disclosure");
}

export async function referenceJourney(root,services) {
  const work=join(root,"reference");
  await mkdir(work,{mode:0o700});
  const password=randomBytes(32).toString("hex"), token=randomBytes(32).toString("hex");
  await writeLocalOperatorAuthState(work,{token,password,credentialsAcknowledged:false});
  let projection;
  for (const reopened of [false,true]) {
    const owner=fixture(process.execPath,[fileURLToPath(new URL("./http-reference.mjs",import.meta.url)),work,services],
      {PATH:"",HOME:work,SERVICE_LASSO_WORKSPACE_ROOT:work});
    try {
      const origin=await owner.ready;
      async function read(ack,status) {
        const response=await fetch(origin+first+(ack?"/acknowledge":""),{
          ...(ack?{method:"POST",headers:{"content-type":"application/json"},body:"{}"}:{}),
          signal:AbortSignal.timeout(10000)});
        assert.equal(response.status,status,"reference first-run status");
        const text=await response.text();
        if (ack || status!==200) assert.ok(!text.includes(token) && !text.includes(password));
        try {return JSON.parse(text);} catch {throw new Error("invalid first-run response");}
      }
      if(!reopened) {
        for(let i=0;i<2;i++){
          const value=await read(false,200);
          projection=publicReveal(value);
          assert.ok(value.firstRun.token===token && value.firstRun.password===password);
        }
        acknowledged(await read(true,200));
      }
      denied(await read(false,404),{token,password});
      denied(await read(true,404),{token,password});
    } finally {assert.equal(await owner.close(),true,"reference shutdown unconfirmed");}
  }
  return projection;
}
