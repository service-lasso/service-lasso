import { isDeepStrictEqual } from "node:util";
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { join, isAbsolute } from "node:path";
import { tmpdir } from "node:os";
import { fixture } from "./http-fixtures.mjs";
const bin = process.argv[2];
assert.ok(isAbsolute(bin));
const root = await mkdtemp(join(tmpdir(), "sl-mcp-http-"));
const catalog = join(root, "catalog"),
  home = join(root, "home");
const key = () => randomBytes(32).toString("hex");
const admin = key(),
  observer = key(),
  reader = key(),
  lifecycle = key();
let success = false;
try {
  await mkdir(home, { mode: 0o700 });
  await mkdir(join(catalog, "demo"), { recursive: true });
  await writeFile(
    join(catalog, "demo/service.json"),
    JSON.stringify({
      id: "demo",
      name: "Demo",
      version: "1",
      description: "Test",
      executable: join(bin, "lasso-process-fixture"),
      args: ["sleep"],
    }),
  );
  for (const [index, raw] of [
    "read-only",
    "disabled",
    "invalid",
    "\ufeffdisabled\ufeff",
    "\ufeff",
    "\u0085disabled",
  ].entries()) {
    const mode = raw.trim() || "read-only";
    const owners = [];
    try {
      const launch = async (native) => {
        const work = join(root, index + (native ? "-native" : "-previous"));
        await mkdir(work, { mode: 0o700 });
        const env = {
          PATH: "",
          HOME: home,
          USERPROFILE: home,
          SERVICE_LASSO_WORKSPACE_ROOT: work,
          SERVICE_LASSO_MCP_MODE: raw,
        };
        const owner = native
          ? fixture(
              join(bin, "lasso-gateway"),
              [
                work,
                catalog,
                join(bin, "lasso-process-custodian"),
                join(bin, "lasso-api"),
              ],
              {
                ...env,
                SERVICE_LASSO_API_TOKEN: admin,
                LASSO_OBSERVER_TOKEN: observer,
                LASSO_MCP_READ_TOKEN: reader,
                LASSO_MCP_LIFECYCLE_TOKEN: lifecycle,
              },
            )
          : fixture(
              process.execPath,
              [join(import.meta.dirname, "http-reference.mjs"), work, catalog],
              { ...env, SERVICE_LASSO_LOCAL_ADMIN_TOKEN: admin },
            );
        owners.push(owner);
        return owner.ready;
      };
      const previous = await launch(false),
        native = await launch(true);
      async function ask(api, method, params = {}, abandon = false) {
        const post = method === "POST";
        const headers = {
          connection: "close",
          accept: post
            ? "application/json, text/event-stream"
            : "text/event-stream",
          ...params,
        };
        const body = post
          ? JSON.stringify({
              jsonrpc: "2.0",
              id: 42,
              method: "tools/list",
              params: {},
            })
          : undefined;
        if (post) headers["content-type"] = "application/json";
        const res = await fetch(api + "/api/mcp", {
          method,
          headers,
          body,
          signal: AbortSignal.timeout(8000),
        });
        assert.equal(res.headers.has("mcp-session-id"), false);
        if (abandon) {
          assert.equal(res.status, 200);
          await res.body.cancel();
          return;
        }
        const raw = await res.text();
        assert.ok(raw.length < 1048576);
        for (const token of [admin, observer, reader, lifecycle])
          assert.ok(!raw.includes(token));
        const message = raw.startsWith("{")
          ? raw
          : raw
              .split("\n")
              .find((l) => l.startsWith("data:"))
              ?.slice(5);
        assert.ok(message, "expected a finite response");
        return {
          status: res.status,
          allow: res.headers.get("allow"),
          body: JSON.parse(message),
        };
      }
      for (const method of ["GET", "DELETE"]) {
        const headers = { "last-event-id": "old", "mcp-session-id": "prior" };
        const before = await ask(previous, method, headers),
          now = await ask(native, method, headers);
        assert.equal(
          before.status,
          mode === "disabled" ? 404 : mode === "read-only" ? 405 : 503,
        );
        assert.ok(isDeepStrictEqual(before, now), "method contract mismatch");
      }
      const auth = { authorization: "Bearer " + reader };
      if (mode === "read-only") {
        assert.equal(
          (await ask(native, "GET", { origin: "https://foreign.invalid" }))
            .status,
          403,
        );
        assert.equal((await ask(native, "POST")).status, 401);
        assert.equal(
          (await ask(native, "POST", { authorization: "Bearer " + lifecycle }))
            .status,
          403,
        );
        for (const api of [previous, native]) {
          const headers =
            api === native ? auth : { "x-service-lasso-admin-token": admin };
          let names;
          for (let n = 0; n < 3; n++) {
            const reply = await ask(api, "POST", headers, n === 1);
            if (n === 1) continue;
            assert.equal(reply.status, 200);
            assert.equal(reply.body.id, 42);
            const list = reply.body.result.tools.map((t) => t.name).sort();
            assert.ok(list.includes("service_lasso_get_service"));
            if (names) assert.deepEqual(names, list);
            names = list;
          }
        }
      } else {
        assert.equal(
          (await ask(native, "POST", auth)).status,
          mode === "disabled" ? 404 : 503,
        );
      }
    } finally {
      const stopped = await Promise.all(owners.map((o) => o.close()));
      assert.ok(stopped.every(Boolean));
    }
  }
  success = true;
} finally {
  if (success) await rm(root, { recursive: true, force: true });
  else console.error("Retained owned MCP continuity root " + root);
}
console.log(
  JSON.stringify({
    ok: true,
    trial: process.argv[3],
    stateless: true,
    methodPairs: 12,
    disconnected: 4,
    reconnected: 4,
  }),
);
