import assert from "node:assert/strict";
import test from "node:test";
import { projectLocalInstances } from "../dist/server/operator-v2-instances.js";

const record = {
  instanceId: "sl_0000000000000001",
  startedAt: "2026-12-01T09:00:00.000Z",
  heartbeatAt: "2026-12-01T09:02:00.000Z",
  apiUrl: "http://127.0.0.1:3097/path-marker?session=fixture#fragment-marker",
  apiPort: 3097,
  status: "active",
  workspaceRoot: "/private/workspace",
  advertisedUrls: ["https://nonlocal.example"],
};

test("AC-P192-3 safely projects only local origins and public lease fields", () => {
  assert.deepEqual(projectLocalInstances([record]), [
    {
      id: record.instanceId,
      name: `Service Lasso (${record.instanceId})`,
      baseUrl: "http://127.0.0.1:3097",
      status: "active",
      lastSeen: record.heartbeatAt,
    },
  ]);
  for (const apiUrl of [
    "http://127.example.test:3097",
    "http://0.0.0.0:3097",
    "http://192.0.2.5:3097",
    "http://label:fixture@127.0.0.1:3097",
    "ftp://127.0.0.1:3097",
    "http://127.0.0.1:3098",
  ]) {
    assert.equal(projectLocalInstances([{ ...record, apiUrl }])[0].baseUrl, null);
  }
  assert.equal(
    projectLocalInstances([{ ...record, apiUrl: "https://[::1]:3097" }])[0].baseUrl,
    "https://[::1]:3097",
  );
  assert.deepEqual(projectLocalInstances([{ ...record, instanceId: "/private/path" }]), []);
});

test("AC-P192-3 instance identity is stable across generations and ambiguity fails closed", () => {
  const historical = {
    ...record,
    status: "stale",
    startedAt: "2026-12-02T09:00:00.000Z",
    heartbeatAt: "invalid",
  };
  assert.equal(projectLocalInstances([historical, record])[0].lastSeen, record.heartbeatAt);
  assert.equal(projectLocalInstances([historical])[0].lastSeen, null);
  const rows = projectLocalInstances([{ ...historical, status: "active" }, record]);
  assert.equal(rows.length, 1);
  assert.equal(rows[0].status, "unknown");
  assert.equal(rows[0].baseUrl, null);
});
