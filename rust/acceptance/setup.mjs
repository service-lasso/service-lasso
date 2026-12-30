// Focused protected enrollment/readiness proof; full first-run migration stays unqualified.
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import assert from "node:assert/strict";
import { spawn, spawnSync, execFileSync } from "node:child_process";
import { randomBytes, createHash } from "node:crypto";
import {
  mkdtemp,
  mkdir,
  writeFile,
  rm,
  readFile,
  rename,
} from "node:fs/promises";
import { join, isAbsolute, resolve } from "node:path";
import { tmpdir, userInfo } from "node:os";
import http from "node:http";
import { fileURLToPath, pathToFileURL } from "node:url";
import { fixture } from "./http-fixtures.mjs";

export const executable = (dir, name) => join(dir, name + (process.platform === "win32" ? ".exe" : ""));
export const privateEnv = () => ({ ...Object.fromEntries(["SystemRoot", "TEMP", "TMP"].filter(k => process.env[k]).map(k => [k, process.env[k]])), PATH: "", TMPDIR: tmpdir() });
const privateWriteCodes = new Set([
  "private_state_acl_failed", "private_state_commit_failed",
  "private_state_protect_failed", "private_state_protect_helper_timeout",
  "private_state_protect_integrity_timeout", "private_state_protect_timeout",
  "private_state_protect_unavailable", "private_state_sid_failed",
  "private_state_system_utilities_unavailable",
]);
export function privateWriteFailureStage(error, PrivateJsonError) {
  return error instanceof PrivateJsonError && privateWriteCodes.has(error.code)
    ? `protected-broker-${error.code}` : "protected-broker-private-json";
}
function normalizeFixtureOwner(target, directory = false) {
  if (process.platform !== "win32") return;
  const result = spawnSync("powershell", ["-NoProfile", "-NonInteractive", "-Command", '$ErrorActionPreference="Stop"; $sid=[System.Security.Principal.WindowsIdentity]::GetCurrent().User; $object=if($env:LASSO_BROKER_FIXTURE_DIRECTORY -eq "1"){[System.IO.DirectoryInfo]::new($env:LASSO_BROKER_FIXTURE_OBJECT)}else{[System.IO.FileInfo]::new($env:LASSO_BROKER_FIXTURE_OBJECT)}; $acl=$object.GetAccessControl(); $acl.SetOwner($sid); $object.SetAccessControl($acl)'], { encoding: "utf8", timeout: 10000, env: {...process.env, LASSO_BROKER_FIXTURE_OBJECT: target, LASSO_BROKER_FIXTURE_DIRECTORY: directory ? "1" : "0"} });
  assert.equal(result.status, 0, "generated fixture owner setup failed");
}
export async function runSetupAcceptance(
  bin,
  { onCatalog, onBeforeInitialized, onInitialized, onStopped, onRestart, stopAfterInitialized = false, stopAfterStopped = false, supervisedInitialized = false } = {},
) {
  assert.ok(bin && isAbsolute(bin), "ABSOLUTE_BIN_DIR required");
  assert.ok(onCatalog === undefined || typeof onCatalog === "function");
  assert.ok(onInitialized === undefined || typeof onInitialized === "function");
  assert.ok(onRestart === undefined || typeof onRestart === "function");
  assert.ok(onStopped === undefined || typeof onStopped === "function");
  assert.equal(typeof stopAfterInitialized, "boolean");
  assert.equal(typeof stopAfterStopped, "boolean");
  assert.ok(!stopAfterStopped || onStopped);
  assert.equal(typeof supervisedInitialized, "boolean");
  assert.ok(onBeforeInitialized === undefined || typeof onBeforeInitialized === "function");
  const { writePrivateJson, PrivateJsonError } = await import(
    new URL("../../dist/runtime/security/private-json.js", import.meta.url)
  );
  const { secretsBrokerUnixSocketPath } = await import(
    new URL("../../dist/runtime/broker/runtime.js", import.meta.url)
  );
  let result;
  let stage = "initialization";
  const gateway = executable(bin, "lasso-gateway");
  const parent = await mkdtemp(join(tmpdir(), "sl2300-enrollment-")),
    root = join(parent, "workspace");
  let child,
    done,
    native,
    clean = true,
    success = false,
    brokerIdentity = {}, ownerSecret;
  const config = randomBytes(32).toString("hex"),
    lifecycle = randomBytes(32).toString("hex"),
    admin = randomBytes(32).toString("hex"),
    observer = randomBytes(32).toString("hex");
  const launch = async (previous) => {
    const supervised = supervisedInitialized && Boolean(brokerIdentity.LASSO_BROKER_STATUS_TARGET);
    const key = supervised ? randomBytes(32) : null;
    if (key) assert.ok(key.some(byte => byte !== 0) && (!previous || !key.equals(previous)));
    native = fixture(
      gateway,
      [
        root,
        join(parent, "catalog"),
        executable(bin, "lasso-process-custodian"),
        executable(bin, "lasso-api"),
      ],
      {
        ...privateEnv(),
        SERVICE_LASSO_API_TOKEN: admin,
        LASSO_MCP_CONFIG_TOKEN: config,
        LASSO_MCP_LIFECYCLE_TOKEN: lifecycle,
        LASSO_OBSERVER_TOKEN: observer,
        LASSO_BROKER_WORKSPACE: "1",
        ...(supervised ? {LASSO_SUPERVISED_HTTP: previous ? "resume-v1" : "start-v1"} : {}),
        ...brokerIdentity,
      },
      {privateInput: key ? (previous ? Buffer.concat([key,previous]) : key) : undefined},
    );
    ownerSecret = key;
    return native.ready;
  };
  const read = async (api, path, token, method = "GET", body) => {
    const r = await fetch(api + path, {
      method,
      headers: {
        ...(token ? { authorization: "Bearer " + token } : {}),
        ...(body ? { "content-type": "application/json" } : {}),
      },
      body: body && JSON.stringify(body),
      signal: AbortSignal.timeout(10000),
    });
    if (
      path === "/api/setup/status" ||
      path.startsWith("/api/runtime/security") ||
      path.startsWith("/api/security")
    )
      assert.equal(r.headers.get("cache-control"), "no-store");
    const text = await r.text();
    for (const secret of [root, admin, observer])
      assert.ok(!text.includes(secret));
    const bodyValue = JSON.parse(text);
    if (path === "/api/setup/status" && r.status === 200)
      assert.equal(bodyValue.setup.operator.osUsername, userInfo().username);
    return { status: r.status, body: bodyValue };
  };
  const security = async (api, initialized) => {
    for (const token of [null, admin, observer])
      for (const path of [
        "/api/runtime/security?unused=1",
        "/api/security?unused=1",
      ]) {
        const result = await read(api, path, token);
        assert.equal(result.status, 200);
        const value = result.body.security ?? result.body;
        assert.equal(value.auth.policy.firstRunPending, !initialized);
        assert.equal(value.auth.policy.localOperatorConfigured, false);
      }
  };
  const bounded = async (p, ms) => {
    let timer;
    try {
      return await Promise.race([
        p,
        new Promise(
          (_, reject) => (timer = setTimeout(() => reject(Error("bound")), ms)),
        ),
      ]);
    } finally {
      clearTimeout(timer);
    }
  };
  const command = (args, env = { PATH: "" }) =>
    spawnSync(gateway, args, {
      // Rust and the reference producer derive the same socket from this root.
      env: { ...privateEnv(), ...env },
      encoding: "utf8",
      timeout: 10000,
    });
  try {
    assert.ok(["linux", "win32"].includes(process.platform), "native Linux or Windows required");
    const windows = process.platform === "win32";
    stage = "pinned-broker-acquisition";
    const peerRoot = join(parent, "peer");
    await mkdir(peerRoot, { mode: 0o700 });
    const acquired = spawnSync(
      windows ? "python" : "python3",
      [
        fileURLToPath(
          new URL("../broker/tests/acquire-reference.py", import.meta.url),
        ),
        peerRoot,
      ],
      {
        encoding: "utf8",
        timeout: 110000,
        maxBuffer: 16384,
        env: { ...process.env },
      },
    );
    assert.equal(acquired.status, 0, "pinned reference Broker acquisition");
    const peer = JSON.parse(acquired.stdout);
    assert.equal(peer.release, "2026.10.15-3590178");
    const broker = peer.binary;
    assert.equal(broker, executable(peerRoot, "secretsbroker"));
    stage = "fresh-workspace-custody";
    assert.equal(command(["--prepare-broker-workspace", root]).status, 0);
    assert.notEqual(command(["--prepare-broker-workspace", root]).status, 0);
    await mkdir(join(parent, "catalog/demo"), { recursive: true });
    await writeFile(
      join(parent, "catalog/demo/service.json"),
      JSON.stringify({
        id: "demo",
        name: "Demo",
        autostart: true,
        executable: executable(bin, "lasso-process-fixture"),
        args: ["sleep"],
      }),
    );
    if (onCatalog) await onCatalog({ catalog: join(parent, "catalog"), root });
    const pristine = await readFile(
      join(root, ".service-lasso/native-state/state.json"),
      "utf8",
    );
    let api = await launch();
    stage = "fresh-http-readiness";
    const fresh = await read(api, "/api/setup/status");
    assert.equal(fresh.status, 200);
    assert.equal(fresh.body.setup.state, "setup_required");
    assert.equal(fresh.body.setup.vault.ready, false);
    await security(api, false);
    assert.equal(
      (await read(api, "/api/setup/bootstrap", null, "POST", {})).status,
      503,
    );
    assert.equal(
      (
        await read(api, "/api/services/demo/start", admin, "POST", {
          confirm: true,
        })
      ).status,
      403,
    );
    assert.equal(await native.close(), true);
    native = null;
    assert.equal(
      await readFile(
        join(root, ".service-lasso/native-state/state.json"),
        "utf8",
      ),
      pristine,
      "fresh listener leaves origin pristine",
    );
    stage = "protected-broker-producer";
    const dir = join(root, ".service-lasso/secretsbroker");
    const workspaceId =
      "slw_" +
      createHash("sha256")
        .update(root.toLowerCase())
        .digest("hex")
        .slice(0, 24);
    const socket = windows ? `\\\\.\\pipe\\service-lasso-secretsbroker-${workspaceId}` : secretsBrokerUnixSocketPath(workspaceId);
    const subject = windows ? execFileSync(join(process.env.SystemRoot, "System32", "whoami.exe"), ["/user", "/fo", "csv", "/nh"], {encoding:"utf8", timeout:5000}).match(/S-1-[0-9-]+/)[0] : String(process.getuid());
    const c = {
      version: 1,
      workspaceId,
      createdAt: new Date().toISOString(),
      apiToken: randomBytes(32).toString("base64url"),
      launchSigningKey: randomBytes(32).toString("base64url"),
      masterKey: randomBytes(32).toString("base64url"),
      transport: { kind: windows ? "windows-named-pipe" : "unix-socket", socketPath: socket },
      transportBinding: { kind: windows ? "windows-sid" : "unix-uid", subject },
      storePath: join(dir, "store.json"),
      auditPath: join(dir, "audit.jsonl"),
      eventsPath: join(dir, "events.jsonl"),
      wrapperPath: join(dir, "master-key-wrapper.json"),
    };
    stage = "protected-broker-private-json";
    try {
      await writePrivateJson(
        join(root, ".service-lasso"),
        join(dir, "runtime-credentials.json"),
        c,
      );
    } catch (error) {
      stage = privateWriteFailureStage(error, PrivateJsonError);
      throw new Error("protected private write failed");
    }
    stage = "protected-broker-directory-owner";
    normalizeFixtureOwner(dir, true);
    const env = {
      ...privateEnv(),
      SECRETSBROKER_MODE: "production",
      SECRETSBROKER_STATE: "ready",
      SECRETSBROKER_MASTER_KEY: c.masterKey,
      SECRETSBROKER_API_TOKEN: c.apiToken,
      SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY: c.launchSigningKey,
      SECRETSBROKER_STORE_PATH: c.storePath,
      SECRETSBROKER_AUDIT_PATH: c.auditPath,
      SECRETSBROKER_EVENTS_PATH: c.eventsPath,
    };
    stage = "protected-broker-key-initialize";
    const key = spawnSync(
      broker,
      ["key", "initialize", "--store", c.storePath, "--audit", c.auditPath],
      { env, cwd: root, encoding: "utf8", timeout: 10000 },
    );
    assert.equal(key.status, 0, "real key initialization");
    stage = "protected-broker-store-owner";
    normalizeFixtureOwner(c.storePath);
    const enrollment = {
      PATH: "",
      LASSO_BROKER_STATUS_TARGET: (windows ? "pipe:" : "unix:") + socket,
      LASSO_BROKER_STATUS_TOKEN: c.apiToken,
    };
    brokerIdentity = {
      LASSO_BROKER_STATUS_TARGET: enrollment.LASSO_BROKER_STATUS_TARGET,
      LASSO_BROKER_STATUS_TOKEN: enrollment.LASSO_BROKER_STATUS_TOKEN,
    };
    const before = await readFile(
      join(root, ".service-lasso/native-state/state.json"),
      "utf8",
    );
    stage = "protected-broker-absent-refusal";
    assert.notEqual(
      command(["--enroll-broker-workspace", root], enrollment).status,
      0,
      "absent genuine Broker denied",
    );
    assert.equal(
      await readFile(
        join(root, ".service-lasso/native-state/state.json"),
        "utf8",
      ),
      before,
    );
    const startBroker = async () => {
      child = spawn(
        broker,
        ["serve", ...(windows ? ["--transport", "windows-named-pipe", "--named-pipe", socket, "--named-pipe-allowed-sid", subject] : ["--transport", "unix-socket", "--unix-socket", socket])],
        { env, cwd: root, stdio: "ignore" },
      );
      done = new Promise((resolve) => {
        child.once("close", (code, signal) => resolve({ code, signal }));
        child.once("error", () => resolve({ error: true }));
      });
      let ready = false;
      for (let i = 0; i < 80 && !ready; i++) {
        ready = await new Promise((resolve) => {
          const request = http.request(
            {
              socketPath: socket,
              path: "/ready",
              headers: { "x-secretsbroker-token": c.apiToken },
              signal: AbortSignal.timeout(500),
            },
            (response) => {
              let bytes = "";
              response.on("data", (chunk) => {
                bytes += chunk;
                if (bytes.length > 8192) request.destroy();
              });
              response.on("end", () => {
                try {
                  resolve(
                    response.statusCode === 200 &&
                      JSON.parse(bytes).ready === true,
                  );
                } catch {
                  resolve(false);
                }
              });
              response.on("error", () => resolve(false));
            },
          );
          request.on("error", () => resolve(false));
          request.end();
        });
        if (!ready) {
          assert.equal(child.exitCode, null);
          await new Promise((resolve) => setTimeout(resolve, 40));
        }
      }
      assert.ok(ready, "real Broker ready");
    };
    stage = "protected-broker-ready";
    await startBroker();
    stage = "protected-broker-wrong-token-refusal";
    assert.notEqual(
      command(["--enroll-broker-workspace", root], {
        ...enrollment,
        LASSO_BROKER_STATUS_TOKEN: randomBytes(32).toString("hex"),
      }).status,
      0,
    );
    assert.equal(
      await readFile(
        join(root, ".service-lasso/native-state/state.json"),
        "utf8",
      ),
      before,
    );
    stage = "genuine-private-probe-enrollment";
    const enrolled = command(["--enroll-broker-workspace", root], enrollment);
    assert.equal(enrolled.status, 0, "bound genuine Broker enrollment");
    assert.deepEqual(JSON.parse(enrolled.stdout), { enrolled: true });
    const state = await readFile(
      join(root, ".service-lasso/native-state/state.json"),
      "utf8",
    );
    for (const secret of [
      c.apiToken,
      c.masterKey,
      c.launchSigningKey,
      socket,
      root,
    ])
      assert.ok(!state.includes(secret), "safe native enrollment record");
    assert.ok(
      JSON.parse(state).documents["broker-enrollment"].metadata.startsWith(
        "broker-runtime-metadata-v1:",
      ),
    );
    stage = "reject-foreign-reopen-before-effects";
    const refused = command(
      [
        root,
        join(parent, "catalog"),
        executable(bin, "lasso-process-custodian"),
        executable(bin, "lasso-api"),
      ],
      {
        PATH: "",
        SERVICE_LASSO_API_TOKEN: admin,
        LASSO_MCP_CONFIG_TOKEN: config,
        LASSO_OBSERVER_TOKEN: observer,
        LASSO_BROKER_WORKSPACE: "1",
        ...brokerIdentity,
        LASSO_BROKER_STATUS_TOKEN: randomBytes(32).toString("hex"),
      },
    );
    assert.equal(refused.status, 1);
    assert.ok(!refused.stdout.includes('"ready"'));
    assert.equal(
      await readFile(
        join(root, ".service-lasso/native-state/state.json"),
        "utf8",
      ),
      state,
    );
    if (onBeforeInitialized) await onBeforeInitialized({root});
    api = await launch();
    const initialized = await read(api, "/api/setup/status");
    assert.equal(initialized.body.setup.vault.ready, true);
    await security(api, true);
    // Read only the generated workspace; never expose its path or journal contents.
    const readLoginAudit = async () => {
      const state = JSON.parse(await readFile(join(root, ".service-lasso/native-state/state.json"), "utf8"));
      const journal = state.documents?.["lifecycle-v1"]?.login_audit;
      return journal ? { accepted: journal.accepted, denied: journal.denied } : null;
    };
    stage = "initialized-trusted-hook";
    if (onInitialized) {
      await onInitialized({
        api, observer, admin, root, lifecycle, readLoginAudit,
        async interruptGateway() {
          const previous = ownerSecret;
          assert.ok(previous);
          assert.equal(await native.interruptOwner(), true);
          native = null;
          const locator=join(root,'.service-lasso/native-instance.json');
          const before=await readFile(locator);
          const args=[root,join(parent,'catalog'),executable(bin,'lasso-process-custodian'),executable(bin,'lasso-api')];
          const profile={...privateEnv(),SERVICE_LASSO_API_TOKEN:admin,LASSO_MCP_CONFIG_TOKEN:config,LASSO_MCP_LIFECYCLE_TOKEN:lifecycle,LASSO_OBSERVER_TOKEN:observer,LASSO_BROKER_WORKSPACE:'1',...brokerIdentity};
          const deny=(input, extra={})=>{
            const rejected=spawnSync(gateway,args,{env:{...profile,...extra},input,timeout:10000});
            assert.equal(rejected.status,1); assert.equal(rejected.stdout.length,0);
          };
          deny(Buffer.alloc(0));
          deny(randomBytes(32),{LASSO_SUPERVISED_HTTP:'resume-v1'});
          deny(Buffer.concat([randomBytes(32),randomBytes(32)]),{LASSO_SUPERVISED_HTTP:'resume-v1'});
          deny(Buffer.concat([randomBytes(32),previous]),{LASSO_SUPERVISED_HTTP:'resume-v1',LASSO_BROKER_STATUS_TOKEN:randomBytes(32).toString('hex')});
          deny(Buffer.concat([randomBytes(32),previous]),{LASSO_SUPERVISED_HTTP:'resume-v1',LASSO_BROKER_STATUS_TARGET:''});
          assert.deepEqual(await readFile(locator),before);
          api = await launch(previous);
          return api;
        },
        async stopBroker() {
          assert.ok(child);
          child.kill("SIGTERM");
          await bounded(done, 3000);
          child = null;
        },
        async startBroker() {
          assert.equal(child, null);
          await startBroker();
        },
      });
      assert.ok(child);
    }
    if (stopAfterInitialized) {
      assert.ok(onInitialized);
      result = {suite: "setup-readiness", ok: true, qualified: false, hooks: {initialized: true, restart: false}};
      success = true;
      return result;
    }
    assert.equal(
      (await read(api, "/api/setup/bootstrap", null, "POST", {})).status,
      409,
    );
    stage = "broker-unavailability-and-restart";
    child.kill("SIGTERM");
    await bounded(done, 3000);
    child = null;
    assert.equal(
      (await read(api, "/api/setup/status")).body.setup.vault.ready,
      true,
      "unavailable Broker remains initialized",
    );
    const held = join(parent, "owned-held-store.json"),
      beforeDrift = await readFile(
        join(root, ".service-lasso/native-state/state.json"),
        "utf8",
      );
    await rename(c.storePath, held);
    for (const path of ["/api/runtime/security", "/api/security"]) {
      const unavailable = await read(api, path);
      assert.equal(unavailable.status, 503);
      assert.equal(unavailable.body.error, "setup_source_unavailable");
    }
    await rename(held, c.storePath);
    assert.equal(
      await readFile(
        join(root, ".service-lasso/native-state/state.json"),
        "utf8",
      ),
      beforeDrift,
    );
    await security(api, true);

    await startBroker();
    assert.equal(await native.close(), true);
    native = null;
    if (onStopped) await onStopped({
      root, catalog: join(parent, "catalog"), admin, observer, brokerIdentity,
      async stopBroker() {
        assert.ok(child);
        child.kill("SIGTERM");
        await bounded(done, 3000);
        child = null;
      },
      async startBroker() {
        assert.equal(child, null);
        await startBroker();
      },
    });
    if (stopAfterStopped) {
      result = {suite: "setup-readiness", ok: true, qualified: false, hooks: {stopped: true}};
      success = true;
      return result;
    }
    api = await launch();
    assert.equal(
      (await read(api, "/api/setup/status")).body.setup.setupMode,
      false,
      "restart preserves initialization",
    );
    await security(api, true);
    stage = "restart-trusted-hook";
    if (onRestart) await onRestart({ api, observer, admin, readLoginAudit });
    assert.equal(await native.close(), true);
    native = null;
    stage = "protected-autostart";
    api = await launch();
    const client = new Client({ name: "setup-proof", version: "1.0.0" });
    try {
      await client.connect(
        new StreamableHTTPClientTransport(new URL("/api/mcp", api), {
          requestInit: { headers: { authorization: "Bearer " + config } },
        }),
      );
      const setAuto = async (args) =>
        (
          await client.callTool({
            name: "service_lasso_set_autostart",
            arguments: args,
          })
        ).structuredContent;
      const preview = await setAuto({ autostart: true });
      assert.equal(preview.status, "preflight");
      const enabled = await setAuto({
        autostart: true,
        execute: true,
        confirmationId: preview.confirmation.id,
        confirmationPhrase: preview.confirmation.confirmationPhrase,
        idempotencyKey: randomBytes(32).toString("hex"),
      });
      assert.equal(enabled.status, "succeeded");
    } finally {
      await client.close();
    }
    assert.equal(await native.close(), true);
    native = null;
    child.kill("SIGTERM");
    await bounded(done, 3000);
    child = null;
    const stateFile = join(root, ".service-lasso/native-state/state.json");
    const beforeOffline = await readFile(stateFile);
    const offline = command(
      [
        root,
        join(parent, "catalog"),
        executable(bin, "lasso-process-custodian"),
        executable(bin, "lasso-api"),
      ],
      {
        PATH: "",
        SERVICE_LASSO_API_TOKEN: admin,
        LASSO_OBSERVER_TOKEN: observer,
        LASSO_BROKER_WORKSPACE: "1",
        ...brokerIdentity,
      },
    );
    assert.equal(offline.status, 1);
    assert.ok(!offline.stdout.includes('"ready"'));
    assert.ok(beforeOffline.equals(await readFile(stateFile)));
    await startBroker();
    api = await launch();
    assert.equal(
      (await read(api, "/api/services", admin)).body.services.find(
        (s) => s.id === "demo",
      ).lifecycle.running,
      true,
    );
    assert.equal(await native.close(), true);
    native = null;
    success = true;
    result = {
      suite: "setup-readiness",
      ok: true,
      proof: "real private Broker enrollment",
      passed: [
        "offline-broker-blocks-autostart-before-write",
        "autostart-resumes-with-live-broker",
        "new-only-origin",
        "protected-reference-identity",
        "real-key-initialize",
        "missing-private-probe-denied-without-write",
        "wrong-private-token-denied-without-write",
        "genuine-bound-probe-commits-authority",
        "wrong-reopen-token-denied-before-effects",
        "no-private-material-in-native-enrollment-record",
        "fresh-public-http-without-lifecycle-write",
        "fresh-effect-denial",
        "bootstrap-unavailable",
        "initialized-public-http",
        "unavailable-remains-initialized",
        "restart-preserves-initialization",
        "genuine-private-broker-restart",
        "matching-public-security-policy",
        "protected-source-drift-denies-public-policy-without-write",
      ],
      qualified: false,
      hooks: {
        initialized: Boolean(onInitialized),
        restart: Boolean(onRestart),
      },
      outsideNativeProof: [
        "native-fresh-bootstrap",
        "protected-local-operator-authentication",
        "windows-producer-qualification",
        "packaged-admin-browser",
      ],
    };
  } catch {
    result = {
      suite: "setup-readiness",
      ok: false,
      qualified: false,
      failures: [stage],
    };
  } finally {
    if (native && !(await native.close())) clean = false;
    if (child) {
      child.kill("SIGTERM");
      try {
        await bounded(done, 3000);
      } catch {
        clean = false;
        child.kill("SIGKILL");
        try {
          await bounded(done, 2000);
        } catch {
          child.unref();
        }
      }
    }
    if (clean && success) await rm(parent, { recursive: true, force: true });
    else {
      console.error("retained owned setup fixture for investigation");
      if (!result) result = { ok: false, qualified: false };
      result.ok = false;
    }
  }
  return result;
}
if (
  process.argv[1] &&
  pathToFileURL(resolve(process.argv[1])).href === import.meta.url
) {
  const result = await runSetupAcceptance(process.argv[2]);
  console.log(JSON.stringify(result));
  process.exitCode = Number(!result.ok);
}
