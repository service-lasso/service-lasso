import test from "node:test";
import assert from "node:assert/strict";
import { loadOperatorV2SecretsBrokerRows } from "../dist/server/operator-v2-secrets-broker.js";

const source = {
  ref: "service/example/password",
  sourceId: "local-store",
  state: "present",
  value: "PRIVATE_VALUE_SENTINEL",
  metadata: { hash: "PRIVATE_HASH_SENTINEL", prefix: "PRIVATE_PREFIX_SENTINEL" },
};
function read(body, statusCode = 200) {
  return loadOperatorV2SecretsBrokerRows({
    services: [],
    management: async (request) => {
      assert.deepEqual(request, { method: "GET", path: "/v1/management/secrets" });
      return { statusCode, body };
    },
  });
}
test("Broker projection only returns closed inventory metadata", async () => {
  assert.deepEqual(await read({ outcome: "ready", results: [source] }), [
    {
      rowId: source.ref,
      provider: "local-store",
      namespace: "service/example",
      ref: source.ref,
      status: "present",
      serviceIds: [],
    },
  ]);
  assert.deepEqual(await read({ outcome: "ready", results: [] }), []);
});
test("Broker inventory fails closed for unavailable and malformed sources", async () => {
  for (const body of [
    {},
    { outcome: "locked", results: [] },
    { outcome: "ready", results: [{}] },
    { outcome: "ready", results: [source, source] },
    ...[{ ref: "/private/path" }, { sourceId: "../private" }, { state: "PRIVATE_STATE_SENTINEL" }].map(
      (change) => ({ outcome: "ready", results: [{ ...source, ...change }] }),
    ),
  ]) {
    await assert.rejects(read(body), { code: "source_unavailable", statusCode: 503 });
  }
  await assert.rejects(read({ message: "PRIVATE_FAILURE_SENTINEL" }, 500), { code: "source_unavailable" });
  await assert.rejects(
    loadOperatorV2SecretsBrokerRows({
      services: [],
      management: async () => {
        throw new Error("PRIVATE_FAILURE_SENTINEL");
      },
    }),
    (error) => error.code === "source_unavailable" && !error.message.includes("PRIVATE"),
  );
});
test("Broker rows reconcile referencing services with canonical namespace imports", async () => {
  const consumer = {
    manifestPath: "/private/manifest",
    manifest: {
      id: "consumer",
      broker: {
        imports: [{ namespace: "service/example", ref: "password", as: "PASSWORD", required: true }],
      },
    },
  };
  const unrelated = {
    manifestPath: "/private/other",
    manifest: { id: "unrelated", env: { TOKEN: "PRIVATE_VALUE_SENTINEL" } },
  };
  const rows = await loadOperatorV2SecretsBrokerRows({
    services: [consumer, unrelated, consumer],
    management: async () => ({ statusCode: 200, body: { outcome: "ready", results: [source] } }),
  });
  assert.deepEqual(rows[0].serviceIds, ["consumer"]);
  assert.doesNotMatch(JSON.stringify(rows), /PRIVATE_|\/private\//);
});
