// Focused protected enrollment/readiness proof; full first-run migration stays unqualified.
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { randomBytes, createHash } from "node:crypto";
import {
  copyFile,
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

export async function runSetupAcceptance(
  bin,
  {
    onCatalog, onInitialized, onStopped,
    onRestart,
    heldHealthWorker = false,
    metricsTrial = false,
    actionTrial = false,
    inboxTrial = null,
    rollbackTrial = null,
  } = {},
) {
  assert.ok(bin && isAbsolute(bin), "ABSOLUTE_BIN_DIR required");
  assert.ok(onCatalog === undefined || typeof onCatalog === "function");
  assert.ok(onInitialized === undefined || typeof onInitialized === "function");
  assert.ok(onRestart === undefined || typeof onRestart === "function");
  assert.ok(onStopped === undefined || typeof onStopped === "function");
  const { writePrivateJson } = await import(
    new URL("../../dist/runtime/security/private-json.js", import.meta.url)
  );
  const { secretsBrokerUnixSocketPath } = await import(
    new URL("../../dist/runtime/broker/runtime.js", import.meta.url)
  );
  let result;
  let stage = "initialization";
  const gateway = join(bin, "lasso-gateway");
  const parent = await mkdtemp(join(tmpdir(), "sl2300-enrollment-")),
    root = join(parent, "workspace");
  let child,
    done,
    native,
    clean = true,
    success = false,
    brokerIdentity = {};
  const operator = randomBytes(32).toString("hex"),
    config = randomBytes(32).toString("hex"),
    admin = randomBytes(32).toString("hex"),
    observer = randomBytes(32).toString("hex");
  const launch = async (worker = join(bin, "lasso-api")) => {
    native = fixture(
      gateway,
      [
        root,
        join(parent, "catalog"),
        join(bin, "lasso-process-custodian"),
        worker,
      ],
      {
        PATH: "",
        TMPDIR: tmpdir(),
        SERVICE_LASSO_API_TOKEN: admin,
        LASSO_MCP_CONFIG_TOKEN: config,
        LASSO_MCP_LIFECYCLE_TOKEN: operator,
        LASSO_OBSERVER_TOKEN: observer,
        LASSO_BROKER_WORKSPACE: "1",
        ...brokerIdentity,
      },
    );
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
      env: { ...env, TMPDIR: tmpdir() },
      encoding: "utf8",
      timeout: 10000,
    });
  try {
    assert.equal(
      process.platform,
      "linux",
      "this focused producer proof currently requires Linux; Windows qualification remains open",
    );
    stage = "pinned-broker-acquisition";
    const peerRoot = join(parent, "peer");
    await mkdir(peerRoot, { mode: 0o700 });
    const acquired = spawnSync(
      "python3",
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
        env: { PATH: process.env.PATH ?? "" },
      },
    );
    assert.equal(acquired.status, 0, "pinned reference Broker acquisition");
    const peer = JSON.parse(acquired.stdout);
    assert.equal(peer.release, "2026.10.15-3590178");
    const broker = peer.binary;
    assert.equal(broker, join(peerRoot, "secretsbroker"));
    stage = "fresh-workspace-custody";
    assert.equal(command(["--prepare-broker-workspace", root]).status, 0);
    assert.notEqual(command(["--prepare-broker-workspace", root]).status, 0);
    const nativeSubcommandsSha256 =
      actionTrial &&
      createHash("sha256")
        .update(await readFile(join(bin, "lasso-process-fixture")))
        .digest("hex");
    const task = (mode) => ({
      mode: "command",
      nativeSubcommandsSha256,
      requiresConfirmation: true,
      timeoutSeconds: 20,
      args: [mode],
    });
    await mkdir(join(parent, "catalog/demo"), { recursive: true });
    await writeFile(
      join(parent, "catalog/demo/service.json"),
      JSON.stringify({
        id: "demo",
        name: "Demo",
        autostart: true,
        executable: join(bin, "lasso-process-fixture"),
        ...(actionTrial
          ? {
              actions: {
                first: task("task-first"),
                next: task("task-next"),
                serial: {
                  mode: "workflow",
                  steps: [
                    { id: "one", actionId: "first" },
                    { id: "two", actionId: "next" },
                  ],
                },
              },
            }
          : {}),
        args: [metricsTrial ? "capture" : "sleep"],
      }),
    );
    if (onCatalog) await onCatalog({ catalog: join(parent, "catalog"), root });
    if (metricsTrial)
      for (const id of ["worker", "database", "oneshot"]) {
        const dir = join(parent, "catalog", id);
        await mkdir(dir);
        await writeFile(
          join(dir, "service.json"),
          JSON.stringify({
            id,
            name: id,
            executable: join(bin, "lasso-process-fixture"),
            args: ["metrics-controlled"],
            ...(id === "worker" ? { depend_on: ["database"] } : {}),
            restartPolicy: {
              enabled: true,
              onCrash: true,
              maxAttempts: 1,
              backoffSeconds: 0,
            },
          }),
        );
      }
    const pristine = await readFile(
      join(root, ".service-lasso/native-state/state.json"),
      "utf8",
    );
    function observeInbox(mode, catalog, env) {
      const result = spawnSync(
        join(bin, "examples/metrics-inbox"),
        [root, catalog, join(bin, "lasso-process-custodian"), mode],
        { env: {...env, TMPDIR:tmpdir()}, timeout: 30000, encoding: "utf8" },
      );
      assert.equal(result.status, 0, mode);
      return result.stdout;
    }
    if (inboxTrial) {
      stage = "fresh-inbox";
      observeInbox("fresh", join(parent, "catalog"), { PATH: "" });
    }
    let api = await launch();
    await assert.rejects(readFile(join(root, ".service-lasso", "native-instance.json")), { code: "ENOENT" });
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
    const socket = secretsBrokerUnixSocketPath(workspaceId);
    const c = {
      version: 1,
      workspaceId,
      createdAt: new Date().toISOString(),
      apiToken: randomBytes(32).toString("base64url"),
      launchSigningKey: randomBytes(32).toString("base64url"),
      masterKey: randomBytes(32).toString("base64url"),
      transport: { kind: "unix-socket", socketPath: socket },
      transportBinding: { kind: "unix-uid", subject: String(process.getuid()) },
      storePath: join(dir, "store.json"),
      auditPath: join(dir, "audit.jsonl"),
      eventsPath: join(dir, "events.jsonl"),
      wrapperPath: join(dir, "master-key-wrapper.json"),
    };
    await writePrivateJson(
      join(root, ".service-lasso"),
      join(dir, "runtime-credentials.json"),
      c,
    );
    const env = {
      PATH: "",
      SECRETSBROKER_MODE: "production",
      SECRETSBROKER_STATE: "ready",
      SECRETSBROKER_MASTER_KEY: c.masterKey,
      SECRETSBROKER_API_TOKEN: c.apiToken,
      SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY: c.launchSigningKey,
      SECRETSBROKER_STORE_PATH: c.storePath,
      SECRETSBROKER_AUDIT_PATH: c.auditPath,
      SECRETSBROKER_EVENTS_PATH: c.eventsPath,
    };
    const key = spawnSync(
      broker,
      ["key", "initialize", "--store", c.storePath, "--audit", c.auditPath],
      { env, cwd: root, encoding: "utf8", timeout: 10000 },
    );
    assert.equal(key.status, 0, "real key initialization");
    const enrollment = {
      PATH: "",
      LASSO_BROKER_STATUS_TARGET: "unix:" + socket,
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
        ["serve", "--transport", "unix-socket", "--unix-socket", socket],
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
    await startBroker();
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
        join(bin, "lasso-process-custodian"),
        join(bin, "lasso-api"),
      ],
      {
        PATH: "",
        SERVICE_LASSO_API_TOKEN: admin,
        LASSO_MCP_CONFIG_TOKEN: config,
        LASSO_MCP_LIFECYCLE_TOKEN: operator,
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
    if (rollbackTrial) {
      stage = "snapshot-pre-effect";
      await rollbackTrial.save(root);
    }
    if (inboxTrial) {
      stage = "capacity-inbox";
      const large = join(parent, "oversized");
      for (let i = 0; i < 257; i++) {
        const id = i === 0 ? "demo" : "item" + i;
        await mkdir(join(large, id), { recursive: true });
        await writeFile(
          join(large, id, "service.json"),
          JSON.stringify({
            id,
            name: id,
            executable: join(bin, "lasso-process-fixture"),
            args: ["sleep"],
          }),
        );
      }
      observeInbox("capacity", large, enrollment);
      stage = "enrolled-inbox";
      const epoch = JSON.parse(
        observeInbox("enrolled", join(parent, "catalog"), enrollment),
      );
      assert.match(epoch, /^[0-9a-f]{64}$/);
      inboxTrial(epoch);
    }
    // The held peer is confined to one initialized listener. Normal
    // startup, restart and MCP controls still use the real API executable.
    const heldPeer = join(parent, "held-health-worker");
    if (heldHealthWorker) await copyFile(join(bin, "examples/faults"), heldPeer);
    api = await launch(heldHealthWorker ? heldPeer : undefined);
    const initialized = await read(api, "/api/setup/status");
    assert.equal(initialized.body.setup.vault.ready, true);
    await security(api, true);
    stage = "initialized-trusted-hook";
    if (onInitialized) {
      await onInitialized({
        api, observer, admin, operator, root,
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
    api = await launch();
    assert.equal(
      (await read(api, "/api/setup/status")).body.setup.setupMode,
      false,
      "restart preserves initialization",
    );
    await security(api, true);
    stage = "restart-trusted-hook";
    if (onRestart) await onRestart({ api, observer, admin });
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
        join(bin, "lasso-process-custodian"),
        join(bin, "lasso-api"),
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
    if (metricsTrial) {
      stage = "metrics-owner-loss";
      const liveMetrics = await read(api, "/api/metrics", admin);
      assert.equal(liveMetrics.status, 200);
      const priorEpoch = liveMetrics.body.services.find(
        (s) => s.serviceId === "demo",
      ).provenance.epoch;
      assert.equal(await native.interruptOwner(), true);
      native = null;
      api = await launch();
      const unavailable = await read(api, "/api/metrics", observer);
      assert.equal(unavailable.status, 503);
      assert.equal(unavailable.body.source.reason, "source_unavailable");
      assert.ok(!Object.hasOwn(unavailable.body, "services"));
      const interrupted = JSON.parse(await readFile(stateFile)).documents[
        "service-metrics-v1"
      ];
      assert.equal(interrupted.epoch, priorEpoch);
      assert.equal(interrupted.services.demo.fault, "interrupted");
      assert.ok(
        (await read(api, "/api/services", admin)).body.services.find(
          (s) => s.id === "demo",
        ).lifecycle.running,
      );
    }
    assert.equal(await native.close(), true);
    native = null;
    if (onStopped) {
      stage = "stopped-trusted-hook";
      await onStopped({root,catalog:join(parent,"catalog"),brokerTarget:enrollment.LASSO_BROKER_STATUS_TARGET,brokerToken:enrollment.LASSO_BROKER_STATUS_TOKEN,
        async stopBroker(){assert.ok(child);child.kill("SIGTERM");await bounded(done,3000);child=null;},
        async startBroker(){assert.equal(child,null);await startBroker();}
      });
      assert.ok(child);
    }
    if (rollbackTrial) {
      stage = "previous-metrics-reader";
      await rollbackTrial.exercise({
        root,
        catalog: join(parent, "catalog"),
        admin,
        observer,
        brokerIdentity,
        read,
      });
    }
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
      console.error("retained owned setup fixture " + parent);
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
  const {accounting}=await import("./offline-accounting.mjs");
  const result = await runSetupAcceptance(process.argv[2],{
    onStopped:({root})=>accounting(process.argv[2],root,"metrics",process.argv[3])
  });
  console.log(JSON.stringify(result));
  process.exitCode = Number(!result.ok);
}
