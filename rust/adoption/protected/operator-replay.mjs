// Operate only on a private derivative. Never copy path-bound Broker credentials.
import assert from "node:assert/strict";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join, dirname } from "node:path";
import { pathToFileURL } from "node:url";
import { setTimeout as delay } from "node:timers/promises";

export async function exerciseReturn({
  root,
  source,
  members,
  digest,
  generated,
  build,
}) {
  assert.equal(source, join(root, "return-protected"), "verified return required");
  const trial = join(root, "writer-trial");
  await mkdir(trial, { mode: 0o700 });
  const workspace = join(trial, "workspace"),
    services = join(trial, "services");
  const load = (name) => import(pathToFileURL(join(build, name)));
  const { McpOperationService } = await load(
    "runtime/operator/mcp-operations.js",
  );
  const { startApiServer } = await load("server/index.js");
  const { readPrivateJson } = await load("runtime/security/private-json.js");
  const verify = async () => {
    for (const [name, pin] of Object.entries(members)) {
      for (const base of [root, source])
        assert.ok(
          digest(await readFile(join(base, name))) === pin,
          "protected original changed",
        );
    }
  };
  await verify();
  for (const [name, pin] of Object.entries(members)) {
    if (name.startsWith("workspace/.service-lasso/secretsbroker/")) continue;
    const file = join(trial, name);
    const bytes = await readFile(join(source, name));
    assert.ok(digest(bytes) === pin, "return member mismatch");
    await mkdir(dirname(file), { recursive: true, mode: 0o700 });
    await writeFile(file, bytes, { flag: "wx", mode: 0o600 });
  }
  for (const name of ["service.json", "data/first"]) {
    await writeFile(
      join(services, "protected-demo", name),
      name === "service.json" ? generated.replay.manifest : "ok",
      { flag: "wx", mode: 0o600 },
    );
  }
  const effect = () =>
    readFile(join(services, "protected-demo/data/effects"), "utf8");
  const privateRoot = join(workspace, ".service-lasso");
  const ledger = async () =>
    (
      await readPrivateJson(
        privateRoot,
        join(privateRoot, "mcp/operations.json"),
      )
    ).operations;
  const interrupted = (await ledger()).find((op) => op.status === "running");
  assert.ok(interrupted);
  const scopes = ["service-lasso:read", "service-lasso:lifecycle:write"];
  const actor = {
    kind: "local-token",
    actorId: "protected-claim-actor",
    clientId: "protected-claim-client",
    scopes,
    permissionProfile: "administrator",
  };
  const authorization = {
    actor,
    authInfo: { token: "", clientId: actor.clientId, scopes, extra: { actor } },
    oauth: {
      enabled: false,
      issuer: null,
      jwksUri: null,
      resource: null,
      audience: null,
      allowedOrigins: [],
    },
  };
  let dispatched = 0;
  const request = {
    authorization,
    action: "service_restart",
    targetIds: ["protected-demo"],
    cancellationSupported: false,
    alwaysAccept: true,
    guardedExecutionId: "a".repeat(64),
    requestFingerprint: "b".repeat(64),
    deduplicateByGuardedExecution: true,
    execute: async () => {
      dispatched++;
      throw new Error("unexpected dispatch");
    },
  };
  const owner = () => new McpOperationService({ workspaceRoot: workspace });
  const repeat = async (service, status) => {
    const result = await service.submit(request);
    assert.equal(result.payload.operation.operationId, interrupted.operationId);
    assert.equal(result.payload.operation.status, status);
    assert.equal(dispatched, 0);
  };
  await repeat(owner(), "running");
  await assert.rejects(
    owner().submit({ ...request, requestFingerprint: "c".repeat(64) }),
    (e) => e.code === "idempotency_conflict",
  );
  const base = "/api/operator/v2/services/protected-demo";
  const { execute, operationId } = generated.replay;
  let fresh, freshBody;
  for (let round = 0; round < 2; round++) {
    const runtime = await startApiServer({
      workspaceRoot: workspace,
      servicesRoot: services,
      port: 0,
      autostart: false,
      monitor: false,
      updateScheduler: false,
    });
    try {
      const call = async (route, body, expected = 200) => {
        const response = await fetch(runtime.url + route, {
          method: body ? "POST" : "GET",
          headers: {
            "x-service-lasso-admin-token": generated.secrets[1],
            "content-type": "application/json",
          },
          body: JSON.stringify(body),
          signal: AbortSignal.timeout(10000),
        });
        const text = await response.text();
        for (const secret of generated.secrets)
          assert.ok(!text.includes(secret), "credential in response");

        assert.equal(response.status, expected);
        if (expected === 409) return JSON.parse(text).error;
        return JSON.parse(text).data;
      };
      // The previous owner binds execution to the absolute workspace. A
      // relocated request must conflict, while its original receipt survives.
      const refusal = await call(base + "/execute", execute, 409);
      assert.equal(refusal.code, "idempotency_conflict");
      const replay = await call("/api/operator/v2/operations/" + operationId);
      assert.equal(replay.operation.operationId, operationId);
      assert.equal(replay.operation.status, "succeeded");
      assert.equal(await effect(), round ? "xx" : "x");
      if (!round) {
        const { definitionRevision } = await call(base + "/action-form");
        const plan = await call(base + "/preview", {
          actionId: "declared_action_run",
          definitionRevision,
          expectedRevision: definitionRevision,
          input: { declaredActionId: "append-once" },
        });
        freshBody = {
          planId: plan.planId,
          idempotencyKey: "fresh-return-2490",
          expectedRevision: plan.expectedRevision,
          confirmationId: plan.confirmation.id,
          confirmationResponse: plan.confirmation.phraseKey,
        };
        const result = await call(base + "/execute", freshBody);
        fresh = result.operation.operationId;
        assert.notEqual(fresh, operationId);
        for (let i = 0; i < 200; i++) {
          if (
            (await call("/api/operator/v2/operations/" + fresh)).operation
              .outcome !== null
          )
            break;
          await delay(20);
        }
      }
      if (round) {
        const same = await call(base + "/execute", freshBody);
        assert.equal(same.operation.operationId, fresh);
      }
      assert.equal(
        (await call("/api/operator/v2/operations/" + fresh)).operation.status,
        "succeeded",
      );
      assert.equal(await effect(), "xx");
    } finally {
      await runtime.stop();
    }
  }
  assert.equal((await ledger()).length, 3);
  // Drive the previous owner's own expiry path without editing any receipt.
  const expired = new McpOperationService({
    workspaceRoot: workspace,
    now: () => new Date(Date.parse(interrupted.expiresAt) + 1),
  });
  const settled = await expired.get(interrupted.operationId, authorization);
  assert.equal(settled.operation.phase, "interrupted");
  await repeat(owner(), "failed");
  // The expired clock also allows the previous owner to retire older
  // terminal receipts. Check the interrupted identity, not a stale total.
  const rows = (await ledger()).filter(
    (op) => op.operationId === interrupted.operationId,
  );
  assert.equal(rows.length, 1);
  assert.equal(rows[0].status, "failed");
  assert.equal(await effect(), "xx");
  await verify();
}
