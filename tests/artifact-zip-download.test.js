import test from "node:test";
import assert from "node:assert/strict";
import { downloadArtifactZip } from "../scripts/artifact-zip-download.mjs";

const ok = (bytes) => ({ arrayBuffer: async () => Uint8Array.from(bytes).buffer });

test("#2118 artifact archive download retries transient failures with bounded backoff", async () => {
  const delays = [];
  let calls = 0;
  const api = async (path) => {
    calls += 1;
    assert.equal(path, "/actions/artifacts/42/zip");
    if (calls < 4) throw new Error("GitHub artifact readback failed with HTTP 404.");
    return ok([1, 2, 3]);
  };
  const bytes = await downloadArtifactZip(api, 42, { sleep: async (ms) => delays.push(ms) });
  assert.deepEqual([...bytes], [1, 2, 3]);
  assert.equal(calls, 4);
  assert.deepEqual(delays, [2000, 4000, 8000]);
});

test("#2118 artifact archive download surfaces the last error after the attempt budget", async () => {
  let calls = 0;
  const api = async () => {
    calls += 1;
    throw new Error(`HTTP 404 attempt ${calls}`);
  };
  await assert.rejects(
    downloadArtifactZip(api, 7, { attempts: 3, sleep: async () => {} }),
    /HTTP 404 attempt 3/u,
  );
  assert.equal(calls, 3);
});

test("#2118 artifact archive download caps the backoff delay", async () => {
  const delays = [];
  const api = async () => { throw new Error("HTTP 502"); };
  await assert.rejects(downloadArtifactZip(api, 1, { attempts: 6, baseDelayMs: 5000, maxDelayMs: 12000, sleep: async (ms) => delays.push(ms) }));
  assert.deepEqual(delays, [5000, 10000, 12000, 12000, 12000]);
});
