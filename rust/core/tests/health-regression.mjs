// Actual previous writer and readers against the Rust in-memory projection.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import {
  recordServiceHealthTransition,
  writeServiceHealthHistory,
  summarizeHealthRegression,
  summarizeServiceHealthRegression,
} from "../../../dist/runtime/health/history.js";
import { getServiceStatePaths } from "../../../dist/runtime/state/paths.js";

const binary = resolve(process.argv[2]);
const root = await mkdtemp(join(tmpdir(), "health-2596-"));
const secret = "PRIVATE-NOT-FOR-PROJECTION";
let paired = 0,
  refusals = 0;
function run(input, valid) {
  const result = spawnSync(binary, [], {
    env: {},
    encoding: "utf8",
    input: JSON.stringify(input),
    timeout: 10000,
  });
  assert.ifError(result.error);
  assert.equal(result.signal, null);
  assert.ok(!(result.stdout + result.stderr).includes(secret));
  if (!valid) {
    assert.equal(result.status, 1);
    assert.equal(result.stdout, "");
    refusals++;
    return;
  }
  assert.equal(result.status, 0, result.stderr);
  return JSON.parse(result.stdout);
}
const at = (n) => new Date(Date.UTC(2026, 0, 1, 0, 0, n)).toISOString();
function history(serviceId, sequence) {
  return {
    serviceId,
    updatedAt: at(10),
    transitions: sequence.map(([n, healthy]) => ({
      serviceId,
      status: healthy ? "healthy" : "unhealthy",
      checkType: "http",
      reason: healthy ? "healthcheck_passed" : "healthcheck_failed",
      at: at(n),
      detail: secret,
      observed: { type: "http", url: secret },
    })),
  };
}
function safe(summary) {
  return JSON.parse(
    JSON.stringify(summary, (key, v) =>
      key === "observed" || key === "detail" ? undefined : v,
    ),
  );
}
const item = (id) => ({ serviceRoot: join(root, id), manifest: { id } });
async function compare(histories) {
  const pairs = [];
  for (const h of histories) {
    const svc = item(h.serviceId);
    await writeServiceHealthHistory(svc, h);
    pairs.push([
      h.serviceId,
      await readFile(getServiceStatePaths(svc.serviceRoot).health, "utf8"),
    ]);
  }
  const actual = run(pairs, true);
  assert.deepEqual(actual, safe(summarizeHealthRegression(histories)));
  for (const h of histories)
    assert.deepEqual(
      actual.services.find((s) => s.serviceId === h.serviceId),
      safe(summarizeServiceHealthRegression(h)),
    );
  paired++;
}
try {
  const rows = [
    history("z", []),
    history("api", [[1, true]]),
    history("@node", [
      [4, false],
      [1, false],
      [3, true],
    ]),
    history("a-b", [
      [2, false],
      [2, true],
      [2, false],
      [4, true],
    ]),
    history("a_b", [[4, false]]),
    history("a.b", [
      [1, false],
      [4, true],
    ]),
    history("0", [[4, true]]),
  ];
  await compare([]);
  await compare(rows);
  await compare([...rows].reverse());
  for (const row of rows) await compare([row]);
  let recorded;
  for (let n = 0; n < 53; n++)
    recorded = await recordServiceHealthTransition(item("flap"), {
      type: "process",
      healthy: n % 2 === 0,
      detail: secret,
    });
  assert.equal(recorded.transitions.length, 50);
  await compare([recorded]);
  const source = rows[2],
    json = JSON.stringify(source),
    id = source.serviceId;
  for (const input of [
    [["other", json]],
    [
      [id, json],
      [id, json],
    ],
    [[id, json.replace('"serviceId"', '"serviceId":"other","serviceId"')]],
    [[id, json.replace('"unhealthy"', '"unknown"')]],
    [[id, json.replace(at(4), "malformed")]],
    [[id, json.replace("healthcheck_failed", secret)]],
    [[id, json.replace('"checkType":"http"', '"checkType":"private"')]],
    [
      [
        id,
        json.replace(
          '"transitions":[{"serviceId":"@node"',
          '"transitions":[{"serviceId":"other"',
        ),
      ],
    ],
    [
      [
        id,
        JSON.stringify({
          ...source,
          transitions: Array(51).fill(source.transitions[0]),
        }),
      ],
    ],
    [[id, json.padEnd(128 * 1024 + 1)]],
    Array(257).fill([id, json]),
  ])
    run(input, false);
  console.log(JSON.stringify({ paired, refusals, qualified: false }));
} finally {
  await rm(root, { recursive: true, force: true });
}
