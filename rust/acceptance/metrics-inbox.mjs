import { runSetupAcceptance } from "./setup.mjs";
import assert from "node:assert/strict";
let epoch;
async function verify({ api, observer }) {
  const get = async (path) => {
    const response = await fetch(api + path, {
      headers: { authorization: "Bearer " + observer },
      redirect: "error",
      signal: AbortSignal.timeout(10000),
    });
    assert.equal(response.status, 200);
    return response.json();
  };
  const row = (await get("/api/metrics")).services[0];
  assert.equal(row.provenance.epoch, epoch);
  assert.equal(row.serviceId, "demo");
  assert.equal(row.process.launchCount, 0);
  assert.equal(row.process.stopCount, 0);
  const {
    inbox: { counts },
  } = await get("/api/operator/inbox/counts");
  assert.equal(counts.read, 1);
  assert.equal(counts.total, 1);
}
const out = await runSetupAcceptance(process.argv[2], {
  onInitialized: verify,
  onRestart: verify,
  inboxTrial: (value) => {
    epoch = value;
  },
});
assert.ok(
  out.ok && out.hooks.initialized && out.hooks.restart && epoch,
  out.failures?.[0],
);
console.log(
  "PASS protected Inbox and metrics joint commit, capacity refusal, transition and restart",
);
