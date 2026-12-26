// Compare the actual legacy HTTP boundary with a generated native service.
// The legacy command writes a marker. The native owner starts a real health fixture.
import assert from "node:assert/strict";
import { readFile, rm } from "node:fs/promises";
import { join } from "node:path";
export const schedules = {
  nightly: { cron: "15 2 * * *", timezone: "Australia/Sydney" },
  disabled: { cron: "* * * * *", enabled: false },
};
const metadata = {
  source: "dagu",
  workflowId: "external.workflow",
  scheduleId: "nightly",
};
const denied = [
  [
    "external",
    { ...metadata, workflowId: "" },
    400,
    "invalid_body",
  ],
  [
    "external",
    { ...metadata, scheduleId: "" },
    400,
    "invalid_body",
  ],
  [
    "external",
    { source: "dagu", scheduleId: "nightly" },
    400,
    "scheduled_metadata_required",
  ],
  [
    "external",
    { source: "dagu", workflowId: "external.workflow" },
    400,
    "scheduled_metadata_required",
  ],
  [
    "external",
    { ...metadata, scheduleId: "missing" },
    404,
    "unknown_action_schedule",
  ],
  [
    "external",
    { ...metadata, scheduleId: "disabled" },
    409,
    "disabled_action_schedule",
  ],
  ["start", metadata, 409, "scheduled_action_not_configured"],
  ["manual", metadata, 409, "manual_only_action"],
];

export async function referenceDagu() {
  const { startApiServer } = await import("../../dist/server/index.js");
  const { makeTempServicesRoot, writeManifest } =
    await import("../../tests/test-helpers.js");
  const { servicesRoot, tempRoot, workspaceRoot } =
    await makeTempServicesRoot("lasso-dagu-ref-");
  const task = {
    mode: "command",
    command: process.execPath,
    args: [
      "-e",
      "require('node:fs').appendFileSync('effect',process.env.SERVICE_LASSO_RUN_SOURCE+'\\n')",
    ],
  };
  const folder = await writeManifest(servicesRoot, "demo", {
    id: "demo",
    name: "Demo",
    description: "External action proof",
    actions: {
      external: { ...task, schedules },
      start: task,
      manual: { ...task, manualOnly: true, schedules },
    },
  });
  let server;
  try {
    server = await startApiServer({ port: 0, servicesRoot, workspaceRoot });
  } catch (error) {
    console.error(
      "Reference startup failed, retained generated root",
      tempRoot,
    );
    throw error;
  }
  try {
    for (const [name, body, status, error] of [
      ...denied,
      ["external", metadata, 200],
    ]) {
      const response = await fetch(
        server.url + "/api/services/demo/actions/" + name + "/runs",
        {
          method: "POST",
          headers: { "content-type": "application/json" },
          signal: AbortSignal.timeout(12000),
          body: JSON.stringify({
            confirm: true,
            actor: { type: "local-root", id: "local-root", permissions: ["*"] },
            ...body,
          }),
        },
      );
      const result = await response.json();
      assert.equal(response.status, status, name);
      if (error) assert.equal(result.error, error);
      else {
        assert.equal(result.ok, true);
        for (const field of Object.keys(metadata))
          assert.equal(result.run.metadata[field], metadata[field]);
      }
    }
    assert.equal(await readFile(join(folder, "effect"), "utf8"), "dagu\n");
  } finally {
    await server.stop();
    await rm(tempRoot, { recursive: true, force: true });
  }
}

export async function exerciseDagu({
  request,
  route,
  key,
  observer,
  submit,
  terminal,
  health,
  runs,
  status,
  close,
  launch,
}) {
  for (const [name, body, code, error] of denied) {
    const result = await request(route(name), {
      body: { confirm: true, ...body },
      status: code,
      idempotency: key(),
    });
    assert.equal(result.error, error);
  }
  await request(route("external"), {
    body: { confirm: true, ...metadata },
    status: 403,
    token: observer,
    idempotency: key(),
  });
  await request(route("external"), {
    body: { confirm: true, ...metadata, params: { unexpected: true } },
    status: 409,
    idempotency: key(),
  });
  assert.equal((await runs("external")).length, 0);
  assert.equal((await status()).running, false);
  const idempotency = key();
  const { run } = await submit("external", idempotency, metadata);
  for (const field of Object.keys(metadata))
    assert.equal(run.metadata[field], metadata[field]);
  assert.equal((await terminal("external", run.runId)).status, "succeeded");
  assert.equal(await health(), "owned-health\n");
  await request(route("external"), {
    body: { confirm: true, ...metadata, workflowId: "different" },
    idempotency,
    status: 409,
  });
  const stopped = await submit("stop", key());
  assert.equal((await terminal("stop", stopped.run.runId)).status, "succeeded");
  await close();
  await launch();
  assert.equal(
    (await submit("external", idempotency, metadata)).run.runId,
    run.runId,
  );
  const actual = await runs("external");
  assert.equal(actual.length, 1);
  assert.equal(actual[0].status, "succeeded");
  assert.equal(actual[0].metadata.source, "dagu");
  assert.equal((await status()).running, false);
}
