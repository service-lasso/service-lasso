import {tmpdir} from "node:os";
// #2489. Only a new, self-provisioned workspace can enter this trial.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import {
  mkdir,
  mkdtemp,
  readFile,
  rm,
  stat,
  writeFile,
} from "node:fs/promises";
import { brokerTrial } from "./broker-trial.mjs";
import { isAbsolute, join, resolve } from "node:path";
import { fixture } from "./http-fixtures.mjs";
import {
  materialFromState,
  readLocalOperatorAuthState,
  writeLocalOperatorAuthState,
} from "../../dist/runtime/auth/local-auth-store.js";

const trial = await brokerTrial(process.argv.slice(3));
const bin = process.argv[2];
assert.ok(
  process.platform === "linux" &&
    process.arch === "x64" &&
    isAbsolute(bin),
);
const tool = (name) => join(bin, "lasso-" + name);
const root = await mkdtemp(join(trial.parent, "lasso-profile-return-"));
const work = join(root, "workspace"),
  services = join(root, "services"),
  state = join(work, ".service-lasso");
const profile = join(state, "local-operator-auth.json");
const identity = join(state, "secretsbroker/runtime-credentials.json");
const token = () => randomBytes(32).toString("base64url");
const admin = token(),
  observer = token(),
  revoked = token(),
  retired = token();
const args = [work, services, tool("process-custodian"), tool("api")];
const env = {
  PATH: "",
  TMPDIR: tmpdir(),
  HOME: root,
  SERVICE_LASSO_API_TOKEN: admin,
  LASSO_OBSERVER_TOKEN: observer,
  LASSO_BROKER_WORKSPACE: "1",
  LASSO_OWNED_BROKER_CATALOG: resolve("services"),
  LASSO_OWNED_BROKER_CACHE: trial.cache(root),
};
let child,
  api,
  passed = false;
const privateValues = [admin, observer, revoked, retired];
const first = "/api/runtime/auth/first-run",
  login = "/api/runtime/auth/local",
  logout = "/api/runtime/auth/logout",
  servicesPath = "/api/services";
async function start() {
  assert.ok(!child);
  child = fixture(tool("gateway"), args, env, {
    startupMs: 60000,
    shutdownMs: 20000,
  });
  api = await child.ready;
}
async function stop() {
  const owner = child;
  child = null;
  assert.ok(await owner.close(), "native owner shutdown unconfirmed");
}
async function request(path, status, body, bearer) {
  const response = await fetch(api + path, {
    method: body ? "POST" : "GET",
    headers: {
      ...(body ? { "content-type": "application/json" } : {}),
      ...(bearer ? { authorization: "Bearer " + bearer } : {}),
    },
    body: body && JSON.stringify(body),
    signal: AbortSignal.timeout(120000),
  });
  assert.equal(response.status, status, path);
  const text = await response.text();
  for (const value of privateValues)
    assert.ok(!text.includes(value), "protected value in response");
  if (
    path === logout ||
    (status < 300 && path.startsWith("/api/runtime/auth/"))
  )
    assert.equal(response.headers.get("cache-control"), "no-store");
  return JSON.parse(text);
}
async function signIn(body) {
  const session = (await request(login, 200, body)).session.token;
  assert.ok(
    typeof session === "string" &&
      session.length >= 32 &&
      !privateValues.includes(session),
  );
  privateValues.push(session);
  await request(servicesPath, 200, undefined, session);
  return session;
}
async function previous(input) {
  assert.ok(!child);
  await writeLocalOperatorAuthState(work, {
    ...input,
    credentialsAcknowledged: true,
    persistPlaintextEnvelope: false,
  });
  const auth = materialFromState(await readLocalOperatorAuthState(work));
  assert.ok(
    auth.verifyLocalSecret(input.token) && auth.verifyPassword(input.password),
  );
  assert.equal((await stat(profile)).mode & 0o7777, 0o600);
  await assert.rejects(stat(join(state, "local-operator-first-run.json")), {
    code: "ENOENT",
  });
  return readFile(profile);
}
try {
  const init = spawnSync(
    tool("gateway"),
    ["--prepare-broker-workspace", work],
    { env: { PATH: "", TMPDIR: tmpdir() }, timeout: 15000 },
  );
  assert.equal(init.status, 0);
  await mkdir(join(services, "demo"), { recursive: true, mode: 0o700 });
  await writeFile(
    join(services, "demo/service.json"),
    JSON.stringify({
      id: "demo",
      name: "Demo",
      executable: tool("process-fixture"),
      args: ["sleep"],
    }),
  );
  await start();
  await request("/api/setup/bootstrap", 201, {});
  const generated = (await request(first, 200)).firstRun;
  assert.ok(
    generated.username === "local-operator" &&
      generated.password &&
      generated.token,
  );
  privateValues.push(generated.password, generated.token);
  await request(first + "/acknowledge", 200, {});
  const current = { method: "token", token: generated.token };
  const password = {
    method: "password",
    username: generated.username,
    password: generated.password,
  };
  const oldSession = await signIn(current);
  await stop();
  const credential = await readFile(identity);
  const original = await readFile(profile);
  const mismatched = await previous({ token: revoked, password: retired });
  const denied = spawnSync(tool("gateway"), args, {
    env,
    input: "",
    timeout: 60000,
    maxBuffer: 16384,
    encoding: "utf8",
  });
  assert.ok(
    !denied.error &&
      denied.status === 1 &&
      !denied.signal &&
      denied.stdout === "",
    "mismatch did not refuse before readiness",
  );
  for (const value of privateValues) assert.ok(!denied.stderr.includes(value));
  assert.ok(denied.stderr.includes("operator authority changed"),"wrong mismatch refusal");
  assert.ok(
    (await readFile(profile)).equals(mismatched) &&
      (await readFile(identity)).equals(credential),
  );
  const returned = await previous({
    token: generated.token,
    password: generated.password,
  });
  assert.ok(!original.equals(returned) && !returned.equals(mismatched));
  const accepted = materialFromState(await readLocalOperatorAuthState(work));
  assert.ok(
    !accepted.verifyLocalSecret(revoked) && !accepted.verifyPassword(retired),
  );
  for (const body of [current, password]) {
    await start();
    await request(first, 404);
    await request(servicesPath, 401, undefined, oldSession);
    await request(login, 401, { method: "token", token: revoked });
    await request(login, 401, { ...password, password: retired });
    const session = await signIn(body);
    await request(logout, 200, {}, session);
    await request(logout, 401, {}, session);
    await request(servicesPath, 401, undefined, session);
    await stop();
    assert.ok(
      (await readFile(identity)).equals(credential) &&
        (await readFile(profile)).equals(returned),
    );
    const journal = await readFile(
      join(state, "native-state/state.json"),
      "utf8",
    );
    for (const value of privateValues)
      assert.ok(!journal.includes(value), "private value persisted");
  }
  passed = true;
} finally {
  if (child) await stop();
  if (passed) await rm(root, { recursive: true, force: true });
  else console.error("Retained private generated return rehearsal", root);
}
console.log(
  JSON.stringify({
    ok: true,
    previousWriter: true,
    peerUnchanged: true,
    priorSessionDenied: true,
    retiredProfileRefused: true,
    token: true,
    password: true,
    logout: true,
    legacyAdmission: false,
    qualified: false,
  }),
);
