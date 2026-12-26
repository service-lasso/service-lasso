import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { fixture } from "./http-fixtures.mjs";
import { randomBytes, createHash } from "node:crypto";
import { readFile, mkdir, mkdtemp, writeFile, rm } from "node:fs/promises";
import { join, isAbsolute } from "node:path";
import { tmpdir } from "node:os";
const bin = process.argv[2];
assert.ok(bin && isAbsolute(bin));
const root = await mkdtemp(join(tmpdir(), "lasso-update-http-"));
const catalog = join(root, "catalog");
let work = join(root, "native");
const token = () => randomBytes(32).toString("hex");
const admin = token(),
  observer = token();
const owners = [];
async function launch(command, args, env) {
  const owner = fixture(command, args, env);
  owners.push(owner);
  return owner.ready;
}
let api;
try {
  await mkdir(catalog);
  await writeFile(
    join(root, "UPDATE-HTTP-FIXTURE"),
    "generated-update-http-v1\n",
  );
  execFileSync(join(bin, "examples/update-http-fixture"), [work], {
    stdio: "inherit",
  });
  // Normal catalog receipts containing generated local bytes, never a remote asset.
  const hash = (data) => createHash("sha256").update(data).digest("hex");
  const prior = "prior local selection",
    next = "next local selection";
  const source = { type: "github-release", repo: "fixture/catalog", tag: "v1" };
  const platform = {
    assetName: "test.zip",
    archiveType: "zip",
    command: "fixture",
    sha256: hash(prior),
  };
  const selection = {
    service_id: "pinned",
    version: "1",
    host: { platform: process.platform, arch: process.arch },
    platform_key: "default",
    repo: source.repo,
    tag: "v1",
    asset_name: "test.zip",
    archive_type: "zip",
    asset_url: null,
    sha256: hash(prior),
    checksum_asset: null,
    command: "fixture",
    args: [],
  };
  let staged;
  for (const [value, data] of [
    [selection, prior],
    [{ ...selection, tag: "v2", sha256: hash(next) }, next],
  ]) {
    const active = join(
      work,
      ".service-lasso/native-state/services/artifacts",
      hash(JSON.stringify(value)),
    );
    const payload = join(active, "payload"),
      command = join(payload, "fixture");
    if (value.tag === "v2") staged = command;
    await mkdir(payload, { recursive: true, mode: 0o700 });
    await writeFile(command, data, { mode: 0o600 });
    await writeFile(
      join(active, "receipt.json"),
      JSON.stringify({
        selection: value,
        sha256: hash(data),
        size: data.length,
        root: payload,
        command,
        args: [],
        reused: false,
        files: { fixture: hash(data) },
      }),
    );
  }
  await mkdir(join(catalog, "pinned"));
  await writeFile(
    join(catalog, "pinned/service.json"),
    JSON.stringify({
      id: "pinned",
      name: "Pinned",
      enabled: false,
      version: "1",
      artifact: { kind: "archive", source, platforms: { default: platform } },
      updates: {
        mode: "install",
        track: "v2",
        candidate: { tag: "v2", sha256: hash(next) },
      },
    }),
  );
  async function start() {
    api = await launch(
      join(bin, "lasso-gateway"),
      [
        work,
        catalog,
        join(bin, "lasso-process-custodian"),
        join(bin, "lasso-api"),
      ],
      {
        PATH: "",
        SERVICE_LASSO_API_TOKEN: admin,
        LASSO_OBSERVER_TOKEN: observer,
      },
    );
  }
  async function stop() {
    assert.equal(await owners.at(-1).close(), true);
    owners.pop();
  }
  await mkdir(join(catalog, "other"));
  await writeFile(
    join(catalog, "other/service.json"),
    JSON.stringify({
      id: "other",
      name: "Other",
      enabled: false,
      executable: join(bin, "lasso-process-fixture"),
    }),
  );
  await start();
  async function request(path, body, status = 200, actor = admin) {
    const r = await fetch(api + path, {
      method: body ? "POST" : "GET",
      headers: {
        "content-type": "application/json",
        "x-service-lasso-admin-token": actor,
      },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(10000),
    });
    if (path.startsWith("/api/operator/v2/") && r.ok)
      assert.equal(r.headers.get("cache-control"), "no-store");
    const text = await r.text();
    for (const secret of [admin, observer, root])
      assert.ok(!text.includes(secret));
    assert.equal(r.status, status, path + " " + text.slice(0, 100));
    const v = JSON.parse(text);
    return v.data ?? v;
  }
  await request("/api/services/pinned/install", { confirm: true });
  const installedTag = async () =>
    (await request("/api/operator/v2/installed?limit=25")).rows.find(
      (r) => r.serviceId === "pinned",
    ).installedVersion;
  assert.equal(await installedTag(), "v1");
  if (process.argv[3]) {
    const probe = process.argv[3];
    assert.ok(isAbsolute(probe));
    assert.equal(hash(await readFile(probe)), process.argv[4]);
    const result = spawnSync(probe, ["updates"], {
      env: {
        PATH: "",
        UPDATE_TEST_ORIGIN: api,
        UPDATE_TEST_ADMIN_TOKEN: admin,
        UPDATE_TEST_OBSERVER_TOKEN: observer,
      },
      encoding: "utf8",
      timeout: 90000,
      maxBuffer: 16384,
    });
    for (const secret of [admin, observer, root])
      assert.ok(!(result.stdout + result.stderr).includes(secret));
    assert.equal(result.status, 0, result.stderr + result.stdout);
    const evidence = JSON.parse(result.stdout);
    for (const k of ["updates", "observerRefused", "sameRootReads"])
      assert.equal(evidence[k], true);
    assert.equal(evidence.downloadArtifactIndependentlyVerified, false);
    assert.equal(evidence.initialInstalledVersion, "v1");
    assert.equal(evidence.installedVersion, "v2");
    assert.deepEqual(
      evidence.receipts.map((r) => r.actionId),
      ["update_check", "update_download", "update_install"],
    );
    assert.equal(
      new Set(evidence.receipts.map((r) => r.receipt.operationId)).size,
      3,
    );
    for (const { receipt } of evidence.receipts) {
      assert.equal(receipt.status, "succeeded");
      assert.equal(receipt.phase, "completed");
      assert.equal(receipt.sourceObservationFailed, false);
      assert.equal(
        (await request("/api/operator/v2/operations/" + receipt.operationId))
          .operation.operationId,
        receipt.operationId,
      );
    }
    await stop();
    await start();
    assert.equal(await installedTag(), "v2");
    console.log(
      "PASS Rust Client confirmed three update operations and v2 after restart",
      result.stdout,
    );
  } else {
    const list = "/api/operator/v2/installed?limit=1";
    await request(list + "&limit=1", undefined, 400);
    const first = await request(list);
    const nextPage = list + "&cursor=" + encodeURIComponent(first.nextCursor);
    await request(nextPage, undefined, 409, observer);
    assert.equal((await request(nextPage)).rows[0].installedVersion, "v1");
    const route = "/api/operator/v2/services/pinned/";
    const call = (tail, ...args) => request(route + tail, ...args);
    const op = (id) => "/api/operator/v2/operations/" + id;
    async function preview(action) {
      const grants = await call("lifecycle-availability");
      const form = await call("update-form");
      const install = action === "update_install";
      const binding = grants.mutationBindings.find(
        (b) => b.actionId === action,
      );
      assert.equal((install ? form : binding).availability.available, true);
      const body = {
        actionId: action,
        definitionRevision: grants.definitionRevision,
        expectedRevision: (install ? form : binding).expectedRevision,
        input: install ? { candidateId: form.candidateId } : {},
      };
      await call("preview", body, 403, observer);
      await call("preview", { ...body, input: { force: true } }, 400);
      await call("preview", { ...body, expectedRevision: "stale" }, 409);
      if (install) {
        assert.equal(form.candidateId, "v2");
        await call("preview", { ...body, input: { candidateId: "v3" } }, 409);
      }
      if (!install) delete body.input;
      const p = await call("preview", body);
      assert.deepEqual(p.effects, [action.slice(7) + "_update"]);
      const execute = {
        idempotencyKey: token(),
        expectedRevision: p.expectedRevision,
        planId: p.planId,
      };
      if (action === "update_check")
        assert.deepEqual(p.confirmation, {
          id: null,
          required: false,
          expiresAt: null,
          phraseKey: null,
        });
      else {
        await call("execute", execute, 409);
        assert.ok(
          p.confirmation.phraseKey.startsWith(
            "confirm " + action.replace("_", "-") + " ",
          ),
        );
        Object.assign(execute, {
          confirmationId: p.confirmation.id,
          confirmationResponse: p.confirmation.phraseKey,
        });
        await call(
          "execute",
          { ...execute, confirmationResponse: "wrong" },
          409,
        );
      }
      await call("execute", execute, 403, observer);
      return execute;
    }
    async function submit(b) {
      const { operation } = await call("execute", b);
      assert.equal(
        (await call("execute", b)).operation.operationId,
        operation.operationId,
      );
      await call("execute", { ...b, planId: "different" }, 409);
      return operation.operationId;
    }
    async function terminal(id, status = "succeeded") {
      for (let i = 0; i < 60; i++) {
        const { operation } = await request(op(id));
        if (!["queued", "running"].includes(operation.status)) {
          assert.equal(operation.status, status);
          return;
        }
        await new Promise((r) => setTimeout(r, 100));
      }
      assert.fail("missing terminal operation");
    }
    assert.equal((await call("update-form")).checkStatus, "not_checked");
    async function login() {
      const response = await fetch(api + "/api/runtime/auth/local", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ method: "token", token: admin }),
      });
      assert.equal(response.status, 200);
      return (await response.json()).session.token;
    }
    const one = await login(),
      two = await login();
    const firstSession = await request(list, undefined, 200, one);
    const page =
      list + "&cursor=" + encodeURIComponent(firstSession.nextCursor);
    await request(page, undefined, 409, two);
    const grants = await call("lifecycle-availability", undefined, 200, one);
    await call("lifecycle-availability", undefined, 403, observer);
    const sessionPlan = await call(
      "preview",
      {
        actionId: "update_check",
        definitionRevision: grants.definitionRevision,
        expectedRevision: grants.definitionRevision,
      },
      200,
      one,
    );
    const sessionBody = {
      idempotencyKey: token(),
      planId: sessionPlan.planId,
      expectedRevision: sessionPlan.expectedRevision,
    };
    await call("execute", sessionBody, 409, two);
    const queued = (await call("execute", sessionBody, 200, one)).operation;
    assert.equal(queued.status, "queued");
    assert.equal(queued.phase, "preflight");
    await request(op(queued.operationId), undefined, 404, two);
    await request(op(queued.operationId) + "/cancel", {}, 404, two);
    await call("execute", sessionBody, 409, two);
    await request("/api/runtime/auth/logout", {}, 200, one);
    await request(op(queued.operationId), undefined, 401, one);
    await new Promise((r) => setTimeout(r, 1250));
    assert.equal((await call("update-form")).checkStatus, "not_checked");
    const cancelled = await submit(await preview("update_check"));
    assert.equal(
      (await request(op(cancelled) + "/cancel", {})).status,
      "requested",
    );
    await terminal(cancelled, "cancelled");
    assert.equal((await call("update-form")).checkStatus, "not_checked");
    const check = await preview("update_check"),
      stale = await preview("update_check");
    const checkId = await submit({
      ...check,
      confirmationId: null,
      confirmationResponse: null,
    });
    assert.equal((await call("execute", check)).operation.operationId, checkId);
    await terminal(checkId);
    await call("execute", stale, 409);
    assert.equal((await call("update-form")).checkStatus, "update_available");
    await terminal(await submit(await preview("update_download")));
    assert.equal(await installedTag(), "v1");
    const install = await preview("update_install");
    const denied = await call("update-form", undefined, 200, observer);
    assert.equal(denied.availability.reasonCode, "permission_denied");
    assert.equal(denied.candidateId, null);
    assert.equal(denied.expectedRevision, null);
    await writeFile(staged, "damaged fixture");
    assert.equal((await call("update-form")).availability.available, false);
    await call("execute", install, 409);
    assert.equal(await installedTag(), "v1");
    await writeFile(staged, next);
    const installed = await submit(install);
    await terminal(installed);
    assert.equal((await call("update-form")).candidateId, null);
    assert.equal(await installedTag(), "v2");
    assert.equal((await request(nextPage)).rows[0].installedVersion, "v1");
    await stop();
    await start();
    await request(nextPage, undefined, 409);
    assert.equal(await installedTag(), "v2");
    assert.equal(await submit(install), installed);
    await terminal(installed);
    assert.equal(
      (await request("/api/services/pinned/updates")).update.state,
      "installed",
    );
    console.log(
      "PASS native operator updates, cancellation, actor, confirmation, selected candidate and restart replay",
    );
  }
} finally {
  for (const owner of owners) assert.equal(await owner.close(), true);
  await rm(root, { recursive: true });
}
