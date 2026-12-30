import test from "node:test";
import assert from "node:assert/strict";
import { createHmac, randomBytes } from "node:crypto";
import { classifyObservation } from "./classify.mjs";

const domain = Buffer.from("service-lasso/2746/frame/v1\0", "ascii");
const lifetimeDomain = Buffer.from("service-lasso/2746/lifetime/v1\0", "ascii");
function syntheticLifetime(key, processId, creationTime) {
  const input = Buffer.alloc(12);
  input.writeUInt32LE(processId, 0);
  input.writeBigUInt64LE(creationTime, 4);
  const tag = createHmac("sha256", key).update(lifetimeDomain).update(input).digest();
  input.fill(0);
  return tag;
}
function frame(role, invocation, key, lifetime) {
  const body = Buffer.concat([Buffer.from("SLF1"), Buffer.from([role]), invocation, lifetime]);
  return Buffer.concat([body, createHmac("sha256", key).update(domain).update(body).digest()]);
}

test("fixture correlation accepts only one authenticated pair within its owned completed attempt", () => {
  const key = randomBytes(32), invocation = randomBytes(16), lifetime = randomBytes(32);
  const left = frame(1, invocation, key, lifetime), right = frame(2, invocation, key, lifetime);
  const valid = { bootstrap: [left], inspector: [right], invocation, key, completed: true, beforeDeadline: true, custody: true, cleanup: true };
  assert.equal(classifyObservation(valid), "match");
  for (const change of [
    { bootstrap: [] }, { inspector: [right, right] }, { bootstrap: [left.subarray(0, -1)] },
    { inspector: [frame(1, invocation, key, lifetime)] },
    { inspector: [frame(2, randomBytes(16), key, lifetime)] },
    { inspector: [frame(2, invocation, randomBytes(32), lifetime)] },
    { inspector: [frame(2, invocation, key, randomBytes(32))] },
    { completed: false }, { beforeDeadline: false }, { custody: false }, { cleanup: false },
  ]) assert.equal(classifyObservation({ ...valid, ...change }), "unavailable");
  key.fill(0); lifetime.fill(0); left.fill(0); right.fill(0);
});

test("synthetic reused process number with a different creation time refuses", () => {
  const key = randomBytes(32), invocation = randomBytes(16);
  const first = syntheticLifetime(key, 42, 100n);
  const same = syntheticLifetime(key, 42, 100n);
  const reused = syntheticLifetime(key, 42, 101n);
  const input = { bootstrap: [frame(1, invocation, key, first)], inspector: [frame(2, invocation, key, same)], invocation, key, completed: true, beforeDeadline: true, custody: true, cleanup: true };
  assert.equal(classifyObservation(input), "match");
  assert.equal(classifyObservation({ ...input, inspector: [frame(2, invocation, key, reused)] }), "unavailable");
  key.fill(0); first.fill(0); same.fill(0); reused.fill(0);
  input.bootstrap[0].fill(0); input.inspector[0].fill(0);
});

test("fixture frame implementations share the specified synthetic vector", () => {
  const key = Buffer.alloc(32, 1), invocation = Buffer.alloc(16, 2);
  const tag = syntheticLifetime(key, 42, 100n);
  const actual = frame(1, invocation, key, tag);
  assert.equal(actual.toString("hex"), "534c4631010202020202020202020202020202020254ee913fb91c8979760d5835002393da25051baef3601ce8ff58dedabcc586f5070233e9bb2bc44ed6e3583d139ea12c1fc757a8463d8608c021520cd4b08631");
  key.fill(0); invocation.fill(0); tag.fill(0); actual.fill(0);
});
