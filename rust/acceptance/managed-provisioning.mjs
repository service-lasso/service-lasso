// Private generated direct-loopback journeys only. Packaged Admin has a separate gate.
import { pathToFileURL } from "node:url";
import assert from "node:assert/strict";
import {
  mkdtemp,
  mkdir,
  writeFile,
  rm,
  readFile,
  stat,
} from "node:fs/promises";
import { join, resolve } from "node:path";
import { brokerTrial } from "./broker-trial.mjs";
import { createHash, randomBytes } from "node:crypto";
import { spawnSync } from "node:child_process";
import { fixture } from "./http-fixtures.mjs";
const trial = await brokerTrial(process.argv.slice(4));
const bin = resolve(process.argv[2]),
  tool = (name) => join(bin, "lasso-" + name);
const root = await mkdtemp(join(trial.parent, "lasso-auth-"));
const work = join(root, "workspace"),
  services = join(root, "services");
const token = () => randomBytes(32).toString("hex"),
  admin = token(),
  observer = token();
let child,
  api,
  stage = "prepare",
  done = false;
const gatewayArgs = [work, services, tool("process-custodian"), tool("api")];
const gatewayEnv = {
  PATH: "",
  SERVICE_LASSO_API_TOKEN: admin,
  LASSO_OBSERVER_TOKEN: observer,
  LASSO_BROKER_WORKSPACE: "1",
  LASSO_OWNED_BROKER_CATALOG: resolve("services"),
  LASSO_OWNED_BROKER_CACHE: trial.cache(root),
};
async function start() {
  child = fixture(tool("gateway"), gatewayArgs, gatewayEnv, {
    startupMs: 60000,
  });
  api = await child.ready;
}
async function request(path, status, body, auth, extra = {}) {
  stage = path + " " + status;
  const response = await fetch(api + path, {
    method: body === undefined ? "GET" : "POST",
    headers: {
      ...(body === undefined ? {} : { "content-type": "application/json" }),
      ...(auth ? { authorization: "Bearer " + auth } : {}),
      ...extra,
    },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(120000),
  });
  assert.equal(response.status, status, stage);
  const value = await response.json();
  if (
    response.ok &&
    (path.endsWith("/local") ||
      path.includes("/first-run") ||
      path.includes("/setup/"))
  )
    assert.equal(response.headers.get("cache-control"), "no-store");
  return value;
}
// Real same-origin fetches from Chromium. Only the fixture document is intercepted.
async function browserJourney(identity) {
  stage = "Chromium login";
  const { chromium } = await import(
    pathToFileURL(join(process.argv[3], "node_modules/playwright/index.mjs"))
  );
  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage();
    const url = api + "/operator-trial";
    await page.route(url, (route) =>
      route.fulfill({
        contentType: "text/html",
        body: '<form><input name="username"><input type="password" name="password"><button>Login</button></form><output></output>',
      }),
    );
    await page.goto(url);
    await page.evaluate(
      ({ login, inventory, logout }) => {
        const form = document.querySelector("form");
        form.onsubmit = async (event) => {
          event.preventDefault();
          const response = await fetch(login, {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({
              method: "password",
              ...Object.fromEntries(new FormData(form)),
            }),
          });
          form.reset();
          const result = [response.status];
          if (response.ok) {
            const { session } = await response.json();
            const headers = { authorization: "Bearer " + session.token };
            result.push((await fetch(inventory, { headers })).status);
            result.push(
              (
                await fetch(logout, {
                  method: "POST",
                  headers: { ...headers, "content-type": "application/json" },
                  body: "{}",
                })
              ).status,
            );
            result.push((await fetch(inventory, { headers })).status);
          }
          document.querySelector("output").textContent = result.join(",");
        };
      },
      { login, inventory, logout },
    );
    for (const [value, expected] of [
      ["wrong", "401"],
      [identity.password, "200,200,200,401"],
    ]) {
      await page.locator("[name=username]").fill(identity.username);
      await page.locator("[name=password]").fill(value);
      await page.locator("button").click();
      await page.waitForFunction(
        (text) => document.querySelector("output").textContent === text,
        expected,
        { timeout: 60000 },
      );
    }
  } finally {
    await browser.close();
  }
}
const setup = "/api/setup/status",
  bootstrap = "/api/setup/bootstrap",
  first = "/api/runtime/auth/first-run",
  ack = first + "/acknowledge",
  login = "/api/runtime/auth/local",
  logout = "/api/runtime/auth/logout",
  inventory = "/api/services";
try {
  assert.equal(
    spawnSync(tool("gateway"), ["--prepare-broker-workspace", work], {
      env: { PATH: "" },
      timeout: 15000,
    }).status,
    0,
  );
  await mkdir(join(services, "demo"), { recursive: true });
  await writeFile(
    join(services, "demo/service.json"),
    JSON.stringify({
      id: "demo",
      name: "Demo",
      executable: tool("process-fixture"),
      args: ["sleep"],
    }),
  );
  const fixtureProgram = join(bin, "examples/broker-fixture");
  const c = {
    workspaceId:
      "slw_" +
      createHash("sha256")
        .update(work.toLowerCase())
        .digest("hex")
        .slice(0, 24),
  };
  const manifest = (missing = false) => ({
    id: "consumer",
    name: "Consumer",
    depend_on: ["ordinary"],
    executable: fixtureProgram,
    args: ["consumer"],
    env: {
      TOKEN: "${token}",
      OPTIONAL: "${optional}",
      ...(missing ? { MISSING: "${requiredAbsent}" } : {}),
    },
    broker: {
      enabled: true,
      imports: [
        {
          namespace: "services/consumer",
          ref: "token",
          as: "TOKEN",
          required: true,
          onChange: { mode: "restart" },
        },
        {
          namespace: "shared/sample",
          ref: "optional",
          as: "OPTIONAL",
          required: false,
        },
        ...(missing
          ? [
              {
                namespace: "services/consumer",
                ref: "requiredAbsent",
                as: "MISSING",
                required: true,
              },
            ]
          : []),
      ],
      exports: [
        {
          namespace: "services/consumer",
          ref: "token",
          source: "broker:generate",
          required: true,
        },
      ],
      accessPolicy: {
        serviceId: "consumer",
        workspace: c.workspaceId,
        grants: [
          {
            namespace: "services/consumer",
            refs: ["token", "requiredAbsent"],
            operations: ["resolve", "create", "rotate"],
            purpose: "private generated consumer proof",
          },
          {
            namespace: "shared/sample",
            refs: ["optional"],
            operations: ["resolve"],
            purpose: "optional proof input",
          },
        ],
      },
      writeback: {
        allowedNamespaces: ["services/consumer"],
        allowedOperations: ["create", "rotate"],
        allowedRefs: ["token"],
        allowOverwrite: false,
        generatedSecrets: [
          {
            ref: "token",
            source: "broker:generate",
            operation: "create",
            required: true,
          },
        ],
      },
    },
  });
  for (const id of ["ordinary", "consumer"]) await mkdir(join(services, id));
  await writeFile(
    join(services, "ordinary/service.json"),
    JSON.stringify({
      id: "ordinary",
      name: "Ordinary",
      executable: fixtureProgram,
      args: ["ordinary"],
    }),
  );
  await writeFile(
    join(services, "consumer/service.json"),
    JSON.stringify(manifest()),
  );
  async function observe() {
    const native = join(work, ".service-lasso/native-state");
    const saved = JSON.parse(
      await readFile(join(native, "state.json"), "utf8"),
    );
    const key = saved.documents["lifecycle-v1"].data_paths.consumer;
    assert.match(key, /^[a-f0-9]{64}$/);
    const path = join(native, "services/run/consumer", key, "observed.json");
    for (let i = 0; i < 100; i++) {
      try {
        const row = JSON.parse(await readFile(path, "utf8"));
        assert.equal(row.optionalAbsent, true);
        assert.equal(row.nativeStatePrivate, true);
        assert.match(row.digest, /^[a-f0-9]{64}$/);
        return row;
      } catch (e) {
        if (e.code !== "ENOENT") throw e;
      }
      await new Promise((r) => setTimeout(r, 40));
    }
    throw Error("consumer not observed");
  }
  const config = join(services, "consumer/service.json");
  const invalid = manifest();
  invalid.broker.writeback.generatedSecrets[0].operation = "rotate";
  await writeFile(config, JSON.stringify(invalid));
  await start();
  await request(bootstrap, 503, {});
  assert.equal((await request(setup, 200)).setup.state, "setup_required");
  await assert.rejects(stat(join(work, ".service-lasso/secretsbroker")), {
    code: "ENOENT",
  });
  assert.equal(await child.close(), true);
  child = null;
  await writeFile(config, JSON.stringify(manifest()));
  await start();
  const fresh = (await request(setup, 200)).setup;
  assert.equal(fresh.state, "setup_required");
  assert.equal(fresh.trustBoundary.localhostBootstrapAllowed, true);
  await request(bootstrap, 403, {}, null, { origin: "http://127.0.0.1:1" });
  await request(bootstrap, 403, {}, null, { "x-forwarded-for": "192.0.2.1" });
  await request(bootstrap, 400, { actor: "admin" });
  assert.equal((await request(setup, 200)).setup.vault.ready, false);
  await request(login, 503, { method: "token", token: observer });
  const result = await request(bootstrap, 201, {});
  assert.equal(result.bootstrap.provisionedSecretCount, 1);
  assert.equal(result.setup.auth.policy.firstRunPending, true);
  assert.equal(result.setup.auth.policy.localOperatorConfigured, true);
  await request(bootstrap, 409, {});
  await request(first, 403, undefined, null, {
    "x-forwarded-host": "remote.invalid",
  });
  const identity = (await request(first, 200)).firstRun;
  assert.ok(
    identity.username === "local-operator" &&
      identity.password !== identity.token,
  );
  const password = {
    method: "password",
    username: identity.username,
    password: identity.password,
  };
  await request(login, 400, { ...password, actor: "admin" });
  await request(login, 400, {
    method: "token",
    token: observer,
    actor: "admin",
  });
  await request(first, 401, undefined, observer);
  await request(ack, 401, {}, observer);
  await request(login, 401, { ...password, password: "wrong" });
  await request(login, 401, { method: "token", token: token() });
  await request(login, 400, { ...password, username: "other" });
  await request(login, 403, password, null, { origin: "http://127.0.0.1:1" });
  await request(inventory, 401);
  const session = (await request(login, 200, password)).session.token;
  assert.ok(session && session !== identity.token);
  await request(inventory, 200, undefined, session);
  await request(logout, 200, {}, session);
  await request(inventory, 401, undefined, session);
  await browserJourney(identity);
  await request(ack, 200, {});
  await request(first, 404);
  await request(ack, 404, {});
  assert.equal(
    (await request(setup, 200)).setup.auth.policy.credentialsAcknowledged,
    true,
  );
  const local = { method: "token", token: identity.token };
  const before = (await request(login, 200, local)).session.token;
  await request("/api/services/consumer/start", 200, { confirm: true }, before);
  const originalConsumer = await observe();
  await request("/api/services/consumer/stop", 200, { confirm: true }, before);
  assert.ok(before !== session);
  assert.equal(await child.close(), true);
  child = null;
  stage = "restart";
  await start();
  await request(inventory, 401, undefined, before);
  await request(first, 404);
  const next = (await request(login, 200, password)).session.token;
  await request(inventory, 200, undefined, next);
  await request("/api/services/consumer/start", 200, { confirm: true }, next);
  const resumed = await observe();
  assert.ok(
    resumed.pid !== originalConsumer.pid &&
      resumed.digest === originalConsumer.digest,
  );
  await request("/api/services/consumer/stop", 200, { confirm: true }, next);
  await request(bootstrap, 409, {});
  const state = join(work, ".service-lasso");
  await assert.rejects(stat(join(state, "local-operator-first-run.json")), {
    code: "ENOENT",
  });
  const file = join(state, "local-operator-auth.json");
  const original = await readFile(file);
  const changed = JSON.parse(original);
  changed.forceSso = !changed.forceSso;
  await writeFile(file, JSON.stringify(changed));
  await request(inventory, 401, undefined, next);
  await request(setup, 503);
  await request(login, 503, { method: "token", token: observer });
  await request(login, 503, password);
  await writeFile(file, original);
  await request(inventory, 401, undefined, next);
  assert.equal(await child.close(), true);
  child = null;
  stage = "login-journal";
  const saved = JSON.parse(
    await readFile(join(state, "native-state/state.json"), "utf8"),
  );
  const journal = saved.documents["lifecycle-v1"].login_audit;
  for (const secret of [
    admin,
    observer,
    identity.password,
    identity.token,
    session,
    before,
    next,
  ])
    assert.ok(!JSON.stringify(journal).includes(secret));
  assert.equal(journal.accepted, 4);
  assert.equal(journal.denied, 3);
  assert.deepEqual(
    journal.blocks.flat().map((line) => {
      const row = JSON.parse(line);
      return [row.metadata.method, row.statusCode];
    }),
    [
      ["password", 401],
      ["token", 401],
      ["password", 200],
      ["password", 401],
      ["password", 200],
      ["token", 200],
      ["password", 200],
    ],
  );
  stage = "incomplete-profile-reopen";
  // Simulate the durable post-enrollment, pre-profile interruption boundary.
  // The generated root is disposable. No replacement operator may be issued.
  const store = join(state, "secretsbroker/store.json");
  const retained = await readFile(store);
  await rm(file);
  const refusal = spawnSync(tool("gateway"), gatewayArgs, {
    env: gatewayEnv,
    timeout: 60000,
    maxBuffer: 8192,
  });
  assert.ok(!refusal.error && refusal.signal === null && refusal.status !== 0);
  assert.equal(refusal.stdout.length, 0);
  await assert.rejects(stat(file), { code: "ENOENT" });
  assert.ok(retained.equals(await readFile(store)));
  done = true;
} finally {
  if (child) await child.close();
  if (done) await rm(root, { recursive: true, force: true });
  else console.error("Retained failed generated operator trial", stage, root);
}
console.log(
  JSON.stringify({
    ok: true,
    chromium: true,
    setup: true,
    password: true,
    token: true,
    logout: true,
    acknowledged: true,
    restart: true,
    drift: true,
    loginAudit: true,
    invalidPolicyDenied: true,
    incompleteProfileDenied: true,
    provisioned: 1,
    warmReused: true,
    qualified: false,
  }),
);
