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

// The previous owner grants implicit local-root. Native anonymous discovery never grants a role.
export async function publicSecurity(origin,identity,legacy=false) {
 const rows=[];
 for(const path of ["/api/runtime/security","/api/security"]){
   const response=await fetch(origin+path,{signal:AbortSignal.timeout(10000)});
   assert.equal(response.status,200,path);
   const text=await response.text();
   assert.ok(!text.includes(identity.token)&&!text.includes(identity.password),"credential in discovery");
   const body=JSON.parse(text);
   const {auth}=path==="/api/security"?body.security:body;
   const {localOperatorConfigured,firstRunPending,credentialsAcknowledged}=auth.policy;
   assert.equal(auth.actor.authenticated,legacy);
   assert.equal(auth.actor.kind,legacy?"local-root":null);
   rows.push({localOperatorConfigured,firstRunPending,credentialsAcknowledged});
 }
 assert.deepEqual(rows[0],rows[1]);
 assert.equal(rows[0].localOperatorConfigured,true);
 assert.equal(typeof rows[0].firstRunPending,"boolean");
 assert.equal(rows[0].credentialsAcknowledged,!rows[0].firstRunPending);
 return rows[0];
}
export function loginProjection(value, identity) {
  const {auth, session} = value;
  assert.ok(Object.keys(value).length === 2 && session?.kind === "local-token" &&
    Object.keys(session).length === 2 && typeof session.token === "string" &&
    session.token.length >= 32 && session.token !== identity.password && session.token !== identity.token,
    "expected independent session");
  const text = JSON.stringify(auth);
  assert.ok(![session.token, identity.token, identity.password].some(secret => text.includes(secret)),
    "private material in sign-in policy");
  assert.equal(auth.contractVersion, "service-lasso.auth-status.v1");
  assert.deepEqual(auth.request, {clientAddress:"127.0.0.1",local:true});
  assert.deepEqual(auth.actor, {authenticated:true, kind:"local-token", actorId:"local-admin-token"});
  assert.equal(auth.mode, "local-token");
  assert.deepEqual(auth.blockers, []);
  assert.equal(auth.policy.localOperatorConfigured, true);
  assert.equal(auth.policy.remoteAuthRequired, false);
  assert.equal(auth.policy.firstRunPending, !auth.policy.credentialsAcknowledged);
  return auth;
}

async function referenceLogin(origin, identity, method) {
  const form = method === "token" ? {method,token:identity.token} :
    {method,username:"local-operator",password:identity.password};
  const post = body => fetch(origin + "/api/runtime/auth/local", {
    method:"POST", headers:{"content-type":"application/json"}, body:JSON.stringify(body),
    signal:AbortSignal.timeout(10000),
  });
  const denied = await post({...form,[method]:"invalid"});
  assert.equal(denied.status, 401);
  const error = await denied.json();
  assert.ok(error.error === "local_auth_rejected" && !error.session);
  const response = await post(form);
  assert.equal(response.status, 200);
  const value = await response.json();
  const auth = loginProjection(value, identity);
  const read = await fetch(origin + "/api/services", {
    headers:{"x-service-lasso-admin-token":value.session.token},
    signal:AbortSignal.timeout(10000),
  });
  assert.equal(read.status, 200);
  await read.arrayBuffer();
  return auth;
}

export async function referenceJourney(root,services) {
  const work=join(root,"reference");
  await mkdir(work,{mode:0o700});
  const password=randomBytes(32).toString("hex"), token=randomBytes(32).toString("hex");
  await writeLocalOperatorAuthState(work,{token,password,credentialsAcknowledged:false});
  let projection;
  const security=[],logins=[];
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
        security.push(await publicSecurity(origin,{password,token},true));
        for(let i=0;i<2;i++){
          const value=await read(false,200);
          projection=publicReveal(value);
          assert.ok(value.firstRun.token===token && value.firstRun.password===password);
        }
        logins.push(await referenceLogin(origin,{password,token},"password"));
        acknowledged(await read(true,200));
      }
      security.push(await publicSecurity(origin,{password,token},true));
      logins.push(await referenceLogin(origin,{password,token},reopened?"password":"token"));
      denied(await read(false,404),{token,password});
      denied(await read(true,404),{token,password});
    } finally {assert.equal(await owner.close(),true,"reference shutdown unconfirmed");}
  }
  return {projection,security,logins};
}
